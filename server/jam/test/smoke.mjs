// A quick end-to-end check against a running server (`npm run dev` in another terminal):
// creates a jam, joins with two people, adds a track, checks the queue, clock and host handover.
// Usage: node test/smoke.mjs [base url, default http://127.0.0.1:8787]

const base = process.argv[2] ?? "http://127.0.0.1:8787";
const wsBase = base.replace(/^http/, "ws");

function fail(why) {
  console.error("FAIL:", why);
  process.exit(1);
}

function join(code, name) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(`${wsBase}/jam/${code}/ws`);
    const inbox = [];
    const waiting = [];
    ws.onmessage = (e) => {
      const m = JSON.parse(e.data);
      const w = waiting.findIndex((x) => x.test(m));
      if (w >= 0) waiting.splice(w, 1)[0].resolve(m);
      else inbox.push(m);
    };
    ws.onerror = reject;
    ws.onopen = () => {
      const person = {
        ws,
        send: (m) => ws.send(JSON.stringify(m)),
        next: (test) =>
          new Promise((res, rej) => {
            const i = inbox.findIndex(test);
            if (i >= 0) return res(inbox.splice(i, 1)[0]);
            waiting.push({ test, resolve: res });
            setTimeout(() => rej(new Error("timeout waiting")), 3000);
          }),
      };
      person.send({ type: "hello", name, service: "spotify" });
      resolve(person);
    };
  });
}

const created = await fetch(`${base}/jam`, { method: "POST" });
if (!created.ok) fail(`create: ${created.status}`);
const { code } = await created.json();
if (!/^[A-Z2-9]{6}$/.test(code)) fail(`code ${code}`);
console.log("jam", code);

const leo = await join(code, "Leo");
const welcome = await leo.next((m) => m.type === "welcome");
if (welcome.state.host !== welcome.you) fail("the first one is not the host");

const amico = await join(code, "Amico");
const w2 = await amico.next((m) => m.type === "welcome");
if (w2.state.members.length !== 2) fail("two members expected");

// Clock: the server's time comes back with our own t0.
const t0 = Date.now();
leo.send({ type: "ping", t0 });
const pong = await leo.next((m) => m.type === "pong");
if (pong.t0 !== t0 || typeof pong.server !== "number") fail("pong");
console.log("round trip", Date.now() - t0, "ms");

// A guest adds a track: it starts for everyone half a second from now.
amico.send({
  type: "add",
  track: { title: "Hotel California", artists: ["Eagles"], duration: 391000, spotify: "40riOy7x9W7GXjyGp4pjAv" },
});
const playing = await leo.next((m) => m.type === "state" && m.state.playing);
if (playing.state.playing.track.title !== "Hotel California") fail("playing");
if (playing.state.playing.since <= pong.server) fail("start not in the future");

// A guest cannot pause by default.
amico.send({ type: "pause" });
const denied = await amico.next((m) => m.type === "error");
if (denied.code !== "not_allowed") fail("guest pause should be denied");

// The host leaves: the role passes to the guest.
leo.send({ type: "leave" });
const handed = await amico.next((m) => m.type === "state" && m.state.members.length === 1);
if (handed.state.host !== w2.you) fail("host handover");

amico.ws.close();
console.log("OK");
process.exit(0);
