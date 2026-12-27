// The controls and the drawing follow web/main.js of fm1-emu, which is under the MIT License.
// licences.txt holds its notice.

const IMAGE = "vave-emulator-only.bin";
const FLASH_WINDOW = 0x02000000;
const ENTRY_OFFSET = 0x120;
const ERASED = 0xff;
const SCREEN_PIXELS = 240 * 240;
const LIGHTS = 41;
const FIRST_NOTE_KEY = 14;
const CONTROLS = 41;
const TURNING_KNOBS = 7;
const MASTER = 7;
const MASTER_MAX = 1023;
const DRAG_PER_CLICK = 12;
const WHEEL_PER_CLICK = 40;
const NOTES = "awsedftgyhujkolp;'";
const FIRST_NOTE = 21;
const BUTTONS = { z: 0, x: 1, " ": 12, 1: 2, 2: 3, 3: 4, 4: 5, 5: 6, 6: 7, 7: 8, 8: 9, 9: 10, 0: 11 };
const RECORD = 13;
const TURNS = {
  ArrowLeft: [0, -1],
  ArrowRight: [0, 1],
  ArrowDown: [1, -1],
  ArrowUp: [1, 1],
  ",": [2, -1],
  ".": [2, 1],
};

// Every file has the version of this one in its address, so a browser never mixes two versions.
const version = new URL(import.meta.url).search;
const panel = document.getElementById("panel");
const startButton = document.getElementById("start");
const statusLine = document.getElementById("status");
const clock = document.getElementById("clock");

function say(text, isWarning = false) {
  statusLine.textContent = text;
  statusLine.classList.toggle("warning", isWarning);
}

async function load(name) {
  const response = await fetch(name + version);
  if (!response.ok) throw new Error(`${name}: HTTP ${response.status}`);
  return response.arrayBuffer();
}

async function loadAll() {
  const [wasm, application] = await Promise.all([load("fm1_web.wasm"), load(IMAGE)]);
  const image = new Uint8Array(ENTRY_OFFSET + application.byteLength).fill(ERASED, 0, ENTRY_OFFSET);
  image.set(new Uint8Array(application), ENTRY_OFFSET);
  // This instance only draws the panel, so it never compiles emulated code.
  const { instance } = await WebAssembly.instantiate(wasm, { env: { fm1_jit_compile: () => 0 } });
  return { wasm, image: image.buffer, drawing: instance.exports };
}

const { wasm, image, drawing } = await loadAll().catch((error) => {
  startButton.textContent = "Not loaded";
  say(`The emulator did not load (${error.message}). Reload the page.`, true);
  throw error;
});
const context = panel.getContext("2d");
panel.width = drawing.panel_width();
panel.height = drawing.panel_height();

let node = null;
let audio = null;
let boots = 0;
let screen = null;
let lights = null;
let master = 900;
const holders = new Uint8Array(CONTROLS);
const latched = new Set();
const clicks = new Int32Array(TURNING_KNOBS);
const glow = new Uint8Array(TURNING_KNOBS + 1);

const send = (message) => node?.port.postMessage(message);

function press(id) {
  holders[id] += 1;
  if (holders[id] === 1) send({ type: "key", id, down: true });
}

function release(id) {
  holders[id] -= 1;
  if (holders[id] === 0) send({ type: "key", id, down: false });
}

function unlatch(id) {
  if (latched.delete(id)) release(id);
}

function turn(knob, steps) {
  clicks[knob] += steps;
  glow[knob] = 10;
  send({ type: "enc", enc: drawing.panel_enc_id(knob), clicks: steps });
}

function setMaster(value) {
  master = Math.max(0, Math.min(MASTER_MAX, Math.round(value)));
  glow[MASTER] = 10;
  send({ type: "pot", value: master });
}

function draw() {
  requestAnimationFrame(draw);
  if (screen) new Uint16Array(drawing.memory.buffer, drawing.panel_lcd(), SCREEN_PIXELS).set(screen);
  if (lights) new Float32Array(drawing.memory.buffer, drawing.panel_leds(), LIGHTS).set(lights);
  screen = lights = null;
  holders.forEach((count, id) => drawing.panel_set(0, id, count > 0 ? 1 : 0));
  clicks.forEach((steps, knob) => drawing.panel_set(1, knob, steps));
  drawing.panel_set(2, 0, master);
  glow.forEach((frames, knob) => {
    drawing.panel_set(3, knob, frames);
    if (frames > 0) glow[knob] -= 1;
  });
  const pixels = drawing.panel_draw();
  if (!pixels) return;
  const bytes = new Uint8ClampedArray(drawing.memory.buffer, pixels, panel.width * panel.height * 4);
  context.putImageData(new ImageData(bytes, panel.width, panel.height), 0, 0);
}
panel.addEventListener("contextrestored", () => drawing.panel_redraw());
requestAnimationFrame(draw);

function place({ clientX, clientY }) {
  const box = panel.getBoundingClientRect();
  return [((clientX - box.left) * panel.width) / box.width, ((clientY - box.top) * panel.height) / box.height];
}

const pointers = new Map();
panel.addEventListener("pointerdown", (event) => {
  const [x, y] = place(event);
  const hit = drawing.panel_hit(x, y);
  if (hit < 0) return;
  panel.setPointerCapture(event.pointerId);
  const id = hit - 100;
  if (latched.has(id)) {
    unlatch(id);
    return;
  }
  pointers.set(event.pointerId, { knob: id < 0 ? hit : -1, held: id, y, rest: 0, latches: event.shiftKey });
  if (id >= 0) press(id);
});
panel.addEventListener("pointermove", (event) => {
  const pointer = pointers.get(event.pointerId);
  if (!pointer) return;
  const [x, y] = place(event);
  const up = pointer.y - y;
  pointer.y = y;
  if (pointer.knob === MASTER) {
    setMaster(master + up * 4);
  } else if (pointer.knob >= 0) {
    pointer.rest += up;
    const steps = Math.trunc(pointer.rest / DRAG_PER_CLICK);
    pointer.rest -= steps * DRAG_PER_CLICK;
    if (steps !== 0) turn(pointer.knob, steps);
  } else if (pointer.held >= FIRST_NOTE_KEY && !pointer.latches) {
    const id = drawing.panel_hit(x, y) - 100;
    if (id < FIRST_NOTE_KEY || id === pointer.held) return;
    release(pointer.held);
    press(id);
    pointer.held = id;
  }
});
function endPointer({ pointerId }) {
  const pointer = pointers.get(pointerId);
  if (!pointer) return;
  pointers.delete(pointerId);
  if (pointer.held < 0) return;
  if (pointer.latches && !latched.has(pointer.held)) latched.add(pointer.held);
  else release(pointer.held);
}
for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) panel.addEventListener(type, endPointer);

let wheel = 0;
panel.addEventListener(
  "wheel",
  (event) => {
    const knob = drawing.panel_hit(...place(event));
    if (event.ctrlKey || knob < 0 || knob > MASTER) return;
    event.preventDefault();
    if (knob === MASTER) {
      setMaster(master - event.deltaY / 2);
      return;
    }
    wheel -= event.deltaY;
    const steps = Math.trunc(wheel / WHEEL_PER_CLICK);
    wheel -= steps * WHEEL_PER_CLICK;
    if (steps !== 0) turn(knob, steps);
  },
  { passive: false },
);

function controlOf({ key, shiftKey }) {
  const note = NOTES.indexOf(key.toLowerCase());
  if (note >= 0) return FIRST_NOTE + note;
  return key === " " && shiftKey ? RECORD : BUTTONS[key.toLowerCase()];
}

const typed = new Map();
addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    for (const id of [...latched]) unlatch(id);
    return;
  }
  if (event.metaKey || event.ctrlKey || event.altKey || event.target.closest?.("select, button, a")) return;
  if (Object.hasOwn(TURNS, event.key)) {
    event.preventDefault();
    turn(...TURNS[event.key]);
    return;
  }
  const id = controlOf(event);
  if (id === undefined) return;
  event.preventDefault();
  if (event.repeat || typed.has(event.code)) return;
  typed.set(event.code, id);
  press(id);
});
addEventListener("keyup", ({ code }) => {
  const id = typed.get(code);
  if (id === undefined) return;
  typed.delete(code);
  release(id);
});

function releaseAll() {
  pointers.clear();
  latched.clear();
  typed.clear();
  holders.forEach((count, id) => {
    if (count > 0) send({ type: "key", id, down: false });
  });
  holders.fill(0);
}
addEventListener("blur", releaseAll);

function boot() {
  releaseAll();
  boots += 1;
  say("The emulator starts.");
  send({
    type: "boot",
    seq: boots,
    wasm: wasm.slice(0),
    image: image.slice(0),
    entry: FLASH_WINDOW + ENTRY_OFFSET,
    mhz: Number(clock.value),
  });
}

let shown = 0;
let work = { busy: 0, sound: 0 };
function report(message) {
  work.busy += message.busy;
  work.sound += (message.quanta * message.frames * 1000) / audio.sampleRate;
  if (message.ms < shown + 1000 && message.ms >= shown) return;
  shown = message.ms;
  const load = Math.round((100 * work.busy) / work.sound);
  work = { busy: 0, sound: 0 };
  if (message.halted) {
    say("The emulated processor has stopped. Reload the page.", true);
  } else if (load >= 100) {
    say(`This computer is too slow for the emulator (load ${load} %), so the sound breaks up. Try the simulation.`, true);
  } else if (Number.isFinite(load)) {
    say(`The emulator uses ${load} % of the time that it has.`);
  }
}

function receive({ data }) {
  if (data.seq !== boots) return;
  if (data.type === "error") {
    say(`The emulator failed: ${data.message}`, true);
  } else if (data.type === "booted") {
    shown = 0;
    send({ type: "pot", value: master });
  } else if (data.type === "frame") {
    screen = data.lcd ?? screen;
    lights = data.leds;
    report(data);
  }
}

async function start() {
  audio ??= new AudioContext({ sampleRate: 44100 });
  await audio.resume();
  await audio.audioWorklet.addModule(`worklet.js${version}`);
  node = new AudioWorkletNode(audio, "fm1", { numberOfInputs: 0, outputChannelCount: [2] });
  node.port.onmessage = receive;
  node.connect(audio.destination);
  startButton.hidden = true;
  boot();
}

startButton.addEventListener("click", () => {
  startButton.disabled = true;
  start().catch((error) => {
    startButton.disabled = false;
    say(`The sound did not start: ${error.message}`, true);
  });
});
clock.addEventListener("change", () => {
  clock.blur();
  if (node) boot();
});
startButton.textContent = "Start";
startButton.disabled = false;
