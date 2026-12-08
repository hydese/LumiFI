// LumiFi Jam server: listening together, each at home, each with their own service account.
//
// Only commands travel here, never audio. One Durable Object per jam keeps who is in, the queue
// in the order tracks were added, what is playing and since when, and the host's permissions.
// Every LumiFi keeps a WebSocket open to its jam's object.
//
// HTTP
//   POST /jam                 -> { code }            a new jam; the first to connect is the host
//   GET  /jam/:code/ws        -> WebSocket           join (max 10 people)
//   GET  /health              -> "ok"
//
// Messages are JSON objects with a "type". Times are milliseconds; "server time" is the
// object's Date.now(), which clients learn to read with "ping"/"pong" (NTP-style).
//
// Client -> server
//   hello    { name, service }                  first message: who you are, which service
//   ping     { t0 }                             -> pong { t0, server }
//   add      { track }                          add to the end of the queue
//   remove   { item }                           host, or whoever added it
//   skip     {}                                 next track (guests need can_skip)
//   pause    {} / resume {}                     (guests need can_pause)
//   seek     { position }                       (guests need can_pause)
//   ended    { item }                           this client finished the track
//   settings { can_skip?, can_pause?, can_remove? }   host only
//   leave    {}
//
// Server -> client
//   welcome  { you, state }                     after hello
//   state    { state }                          after every change
//   pong     { t0, server }
//   error    { code, message }
//
// A track is "abstract" so every LumiFi can find it in its own service:
//   { title, artists: [..], duration, isrc?, spotify? }  (spotify: the track id, when known)

export interface Env {
  JAM: DurableObjectNamespace;
}

const MAX_PEOPLE = 10;
/// Commands take effect this far ahead, so every LumiFi gets them in time to start together.
const LEAD_MS = 500;
/// The first track of a silent jam: nobody has it open yet, and Spotify takes a moment.
const COLD_LEAD_MS = 2500;
/// After the longest version of a track should have ended, move on anyway after this long.
const END_GRACE_MS = 5000;
/// Jam codes: no 0/O, 1/I/L, so they read aloud and type easily.
const CODE_LETTERS = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";
const CODE_LENGTH = 6;

type Track = {
  title: string;
  artists: string[];
  duration: number;
  isrc?: string;
  spotify?: string;
};

type Item = { item: string; track: Track; by: string };

type Member = { id: string; name: string; service: string; joined: number };

type Playing = {
  item: string;
  track: Track;
  by: string;
  /// Position (ms) at `since` (server time); while playing, position = at + (now - since).
  at: number;
  since: number;
  paused: boolean;
};

type Settings = { can_skip: boolean; can_pause: boolean; can_remove: boolean };

type State = {
  code: string;
  host: string | null;
  members: Member[];
  queue: Item[];
  playing: Playing | null;
  /// What has played, oldest first: "Salva la jam come playlist" at the end.
  played: Track[];
  settings: Settings;
};

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    const parts = url.pathname.split("/").filter(Boolean);
    if (parts.length === 1 && parts[0] === "health") {
      return new Response("ok");
    }
    if (request.method === "POST" && parts.length === 1 && parts[0] === "jam") {
      // A fresh code; a code already in use (someone connected) is not reused.
      for (let attempt = 0; attempt < 8; attempt++) {
        const code = newCode();
        const stub = env.JAM.get(env.JAM.idFromName(code));
        const taken = await stub.fetch(`https://jam/${code}/claim`, { method: "POST" });
        if (taken.ok) {
          return Response.json({ code });
        }
      }
      return new Response("no free code", { status: 503 });
    }
    if (parts.length === 3 && parts[0] === "jam" && parts[2] === "ws") {
      const code = parts[1].toUpperCase();
      if (!validCode(code)) {
        return new Response("bad code", { status: 404 });
      }
      if (request.headers.get("Upgrade") !== "websocket") {
        return new Response("websocket only", { status: 426 });
      }
      const stub = env.JAM.get(env.JAM.idFromName(code));
      return stub.fetch(new Request(`https://jam/${code}/ws`, request));
    }
    return new Response("not found", { status: 404 });
  },
};

function newCode(): string {
  const bytes = new Uint8Array(CODE_LENGTH);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => CODE_LETTERS[b % CODE_LETTERS.length]).join("");
}

function validCode(code: string): boolean {
  return code.length === CODE_LENGTH && [...code].every((c) => CODE_LETTERS.includes(c));
}

function newId(): string {
  return crypto.randomUUID().slice(0, 8);
}

/// One jam. Uses the WebSocket hibernation API: the object can sleep between messages, so its
/// state lives in storage and each socket carries its member id as an attachment.
export class Jam {
  state: DurableObjectState;
  jam: State | null = null;

  constructor(state: DurableObjectState) {
    this.state = state;
  }

  async load(code: string): Promise<State> {
    if (this.jam) {
      return this.jam;
    }
    const saved = await this.state.storage.get<State>("jam");
    this.jam = saved ?? {
      code,
      host: null,
      members: [],
      queue: [],
      playing: null,
      played: [],
      settings: { can_skip: true, can_pause: false, can_remove: false },
    };
    return this.jam;
  }

  async save() {
    await this.state.storage.put("jam", this.jam);
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    const [code, what] = url.pathname.split("/").filter(Boolean);
    const jam = await this.load(code);
    if (what === "claim") {
      // A code is free while nobody has ever been in it and it was not handed out.
      const claimed = await this.state.storage.get<boolean>("claimed");
      if (claimed || jam.members.length > 0) {
        return new Response("taken", { status: 409 });
      }
      await this.state.storage.put("claimed", true);
      await this.save();
      return new Response("ok");
    }
    if (what === "ws") {
      const claimed = await this.state.storage.get<boolean>("claimed");
      if (!claimed) {
        return new Response("no such jam", { status: 404 });
      }
      if (this.state.getWebSockets().length >= MAX_PEOPLE) {
        return new Response("jam full", { status: 403 });
      }
      const pair = new WebSocketPair();
      this.state.acceptWebSocket(pair[1]);
      pair[1].serializeAttachment({ id: null });
      return new Response(null, { status: 101, webSocket: pair[0] });
    }
    return new Response("not found", { status: 404 });
  }

  async webSocketMessage(ws: WebSocket, raw: string | ArrayBuffer) {
    let message: any;
    try {
      message = JSON.parse(typeof raw === "string" ? raw : new TextDecoder().decode(raw));
    } catch {
      return send(ws, { type: "error", code: "bad_message", message: "not JSON" });
    }
    const now = Date.now();
    if (message.type === "ping") {
      return send(ws, { type: "pong", t0: message.t0, server: now });
    }
    // After hibernation the object starts empty: the jam is in storage (saved at claim).
    const jam = this.jam ?? (await this.state.storage.get<State>("jam"));
    if (!jam) {
      return send(ws, { type: "error", code: "no_jam", message: "" });
    }
    this.jam = jam;
    const me: string | null = ws.deserializeAttachment()?.id ?? null;

    if (message.type === "hello") {
      if (me) {
        return;
      }
      const member: Member = {
        id: newId(),
        name: String(message.name ?? "").slice(0, 40) || "Ospite",
        service: String(message.service ?? "spotify"),
        joined: now,
      };
      jam.members.push(member);
      if (!jam.host) {
        jam.host = member.id;
      }
      ws.serializeAttachment({ id: member.id });
      await this.save();
      send(ws, { type: "welcome", you: member.id, state: jam });
      return this.broadcast();
    }
    if (!me) {
      return send(ws, { type: "error", code: "no_hello", message: "say hello first" });
    }
    const host = jam.host === me;
    const deny = () => send(ws, { type: "error", code: "not_allowed", message: message.type });

    switch (message.type) {
      case "add": {
        const track = cleanTrack(message.track);
        if (!track) {
          return send(ws, { type: "error", code: "bad_track", message: "" });
        }
        jam.queue.push({ item: newId(), track, by: me });
        if (!jam.playing) {
          this.startNext(now, COLD_LEAD_MS);
        }
        break;
      }
      case "remove": {
        const at = jam.queue.findIndex((i) => i.item === message.item);
        if (at < 0) return;
        if (!host && jam.queue[at].by !== me && !jam.settings.can_remove) return deny();
        jam.queue.splice(at, 1);
        break;
      }
      case "skip": {
        if (!host && !jam.settings.can_skip) return deny();
        this.startNext(now);
        break;
      }
      case "pause": {
        if (!host && !jam.settings.can_pause) return deny();
        const p = jam.playing;
        if (!p || p.paused) return;
        const when = now + LEAD_MS;
        p.at = p.at + (when - p.since);
        p.since = when;
        p.paused = true;
        await this.state.storage.deleteAlarm();
        break;
      }
      case "resume": {
        if (!host && !jam.settings.can_pause) return deny();
        const p = jam.playing;
        if (!p || !p.paused) return;
        p.since = now + LEAD_MS;
        p.paused = false;
        await this.scheduleEnd();
        break;
      }
      case "seek": {
        if (!host && !jam.settings.can_pause) return deny();
        const p = jam.playing;
        if (!p) return;
        p.at = Math.max(0, Math.min(Number(message.position) || 0, p.track.duration));
        p.since = now + LEAD_MS;
        if (!p.paused) await this.scheduleEnd();
        break;
      }
      case "ended": {
        // Versions differ in length: move on when everyone has finished, or when the alarm
        // says the longest should have ended.
        const p = jam.playing;
        if (!p || p.item !== message.item) return;
        const done: string[] = (await this.state.storage.get<string[]>("ended")) ?? [];
        if (!done.includes(me)) done.push(me);
        await this.state.storage.put("ended", done);
        if (jam.members.every((m) => done.includes(m.id))) {
          this.startNext(now);
          break;
        }
        return;
      }
      case "settings": {
        if (!host) return deny();
        for (const key of ["can_skip", "can_pause", "can_remove"] as const) {
          if (typeof message[key] === "boolean") jam.settings[key] = message[key];
        }
        break;
      }
      case "leave": {
        ws.close(1000, "left");
        return this.drop(me);
      }
      default:
        return send(ws, { type: "error", code: "unknown", message: String(message.type) });
    }
    if (jam.playing && !jam.playing.paused) {
      await this.scheduleEnd();
    }
    await this.save();
    this.broadcast();
  }

  async webSocketClose(ws: WebSocket) {
    const me: string | null = ws.deserializeAttachment()?.id ?? null;
    if (me) await this.drop(me);
  }

  async webSocketError(ws: WebSocket) {
    await this.webSocketClose(ws);
  }

  /// Someone left: the host role passes to the first guest who joined.
  async drop(id: string) {
    const jam = this.jam ?? (await this.state.storage.get<State>("jam"));
    if (!jam) return;
    this.jam = jam;
    jam.members = jam.members.filter((m) => m.id !== id);
    if (jam.host === id) {
      jam.host = [...jam.members].sort((a, b) => a.joined - b.joined)[0]?.id ?? null;
    }
    if (jam.members.length === 0) {
      // Nobody left: the jam stops; the code stays taken so an old link does not open a
      // stranger's new jam.
      jam.playing = null;
      await this.state.storage.deleteAlarm();
    }
    await this.save();
    this.broadcast();
  }

  /// The next track starts for everyone a moment from now.
  startNext(now: number, lead = LEAD_MS) {
    const jam = this.jam!;
    if (jam.playing) {
      jam.played.push(jam.playing.track);
    }
    const next = jam.queue.shift();
    jam.playing = next
      ? { item: next.item, track: next.track, by: next.by, at: 0, since: now + lead, paused: false }
      : null;
    void this.state.storage.delete("ended");
  }

  /// Wakes the jam when the track should be over everywhere, in case some LumiFi never says.
  async scheduleEnd() {
    const p = this.jam?.playing;
    if (!p || p.paused) return;
    const left = p.track.duration - p.at;
    await this.state.storage.setAlarm(p.since + left + END_GRACE_MS);
  }

  async alarm() {
    const jam = this.jam ?? (await this.state.storage.get<State>("jam"));
    if (!jam || !jam.playing || jam.playing.paused) return;
    this.jam = jam;
    this.startNext(Date.now());
    await this.scheduleEnd();
    await this.save();
    this.broadcast();
  }

  broadcast() {
    const text = JSON.stringify({ type: "state", state: this.jam });
    for (const ws of this.state.getWebSockets()) {
      try {
        ws.send(text);
      } catch {
        // Closed meanwhile: webSocketClose cleans up.
      }
    }
  }
}

function send(ws: WebSocket, message: unknown) {
  try {
    ws.send(JSON.stringify(message));
  } catch {
    // Closed meanwhile.
  }
}

function cleanTrack(t: any): Track | null {
  if (!t || typeof t.title !== "string" || !Array.isArray(t.artists)) return null;
  const duration = Number(t.duration);
  if (!Number.isFinite(duration) || duration <= 0) return null;
  return {
    title: t.title.slice(0, 200),
    artists: t.artists.slice(0, 10).map((a: unknown) => String(a).slice(0, 100)),
    duration: Math.round(duration),
    isrc: typeof t.isrc === "string" ? t.isrc.slice(0, 20) : undefined,
    spotify: typeof t.spotify === "string" ? t.spotify.slice(0, 40) : undefined,
  };
}
