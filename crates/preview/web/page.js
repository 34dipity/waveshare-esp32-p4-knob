const SIDE = 466;
const DEVICE = 560;
const CENTER = DEVICE / 2;
const SCREEN_RADIUS = SIDE / 2;
const RING_INNER = 233;
const RING_OUTER = 280;
const DETENT_DEGREES = 18;
const SHOWN_LINES = 300;
const POLL_MS = 50;
const MOVE_MS = 30;
const SVG = "http://www.w3.org/2000/svg";

const device = document.getElementById("device");
const frame = document.getElementById("frame");
const dial = document.getElementById("dial");
const contact = document.getElementById("contact");
const log = document.getElementById("log");
const statusLine = document.getElementById("status");
const linkButton = document.getElementById("link");

let nextLine = 0;
let shownFrame = 0;
let linked = true;
let dialDegrees = 0;
let holding = null;
let ringAngle = 0;
let ringRest = 0;
let heldMove = null;
let moveTimer = null;

for (let index = 0; index < 360 / DETENT_DEGREES; index++) {
	const tick = document.createElementNS(SVG, "line");
	const angle = (index * DETENT_DEGREES * Math.PI) / 180;
	const inner = index === 0 ? 242 : 252;
	tick.setAttribute("x1", String(CENTER + inner * Math.sin(angle)));
	tick.setAttribute("y1", String(CENTER - inner * Math.cos(angle)));
	tick.setAttribute("x2", String(CENTER + 270 * Math.sin(angle)));
	tick.setAttribute("y2", String(CENTER - 270 * Math.cos(angle)));
	tick.setAttribute("stroke", "currentColor");
	tick.setAttribute("stroke-width", index === 0 ? "6" : "2");
	dial.append(tick);
}

async function send(lines) {
	try {
		const response = await fetch("/input", {
			method: "POST",
			headers: { "X-Knob-Input": "1", "Content-Type": "text/plain" },
			body: lines.join("\n"),
		});
		if (!response.ok) {
			statusLine.textContent = `The simulator refused an input: ${await response.text()}`;
		}
	} catch {
		statusLine.textContent =
			"The simulator stopped, so the page can't send inputs.";
	}
}

function turnDial(degrees) {
	dialDegrees = (dialDegrees + degrees) % 360;
	dial.setAttribute("transform", `rotate(${dialDegrees} ${CENTER} ${CENTER})`);
}

function turn(clockwise) {
	turnDial(clockwise ? DETENT_DEGREES : -DETENT_DEGREES);
	send([clockwise ? "turn cw" : "turn ccw"]);
}

function place(event) {
	const box = device.getBoundingClientRect();
	const scale = box.width / DEVICE;
	const x = (event.clientX - box.left) / scale;
	const y = (event.clientY - box.top) / scale;
	return { x, y, distance: Math.hypot(x - CENTER, y - CENTER) };
}

function screenPoint(where) {
	const x = Math.floor(where.x - (CENTER - SCREEN_RADIUS));
	const y = Math.floor(where.y - (CENTER - SCREEN_RADIUS));
	return x >= 0 && y >= 0 && x < SIDE && y < SIDE ? { x, y } : null;
}

function showContact(point) {
	contact.setAttribute("cx", String(point.x));
	contact.setAttribute("cy", String(point.y));
	contact.setAttribute("visibility", "visible");
}

function sendHeldMove() {
	moveTimer = null;
	if (heldMove !== null && holding === "screen") {
		send([`touch ${heldMove.x} ${heldMove.y}`]);
		heldMove = null;
	}
}

device.addEventListener(
	"wheel",
	(event) => {
		event.preventDefault();
		const unit = event.deltaMode === 0 ? 100 : 1 / 3;
		const movement = -event.deltaY / unit;
		turnDial(movement * DETENT_DEGREES);
		send([`wheel ${movement.toFixed(3)}`]);
	},
	{ passive: false },
);

device.addEventListener("pointerdown", (event) => {
	const where = place(event);
	const point = screenPoint(where);
	if (where.distance <= SCREEN_RADIUS && point !== null) {
		holding = "screen";
		showContact(point);
		send([`touch ${point.x} ${point.y}`]);
	} else if (where.distance >= RING_INNER && where.distance <= RING_OUTER) {
		holding = "ring";
		ringAngle = Math.atan2(where.y - CENTER, where.x - CENTER);
		ringRest = 0;
	} else {
		return;
	}
	event.preventDefault();
	device.focus();
	device.setPointerCapture(event.pointerId);
});

device.addEventListener("pointermove", (event) => {
	if (holding === "screen") {
		const point = screenPoint(place(event));
		if (point === null) {
			return;
		}
		showContact(point);
		heldMove = point;
		if (moveTimer === null) {
			moveTimer = setTimeout(sendHeldMove, MOVE_MS);
		}
	} else if (holding === "ring") {
		const where = place(event);
		const angle = Math.atan2(where.y - CENTER, where.x - CENTER);
		let step = ((angle - ringAngle) * 180) / Math.PI;
		step = ((step + 540) % 360) - 180;
		ringAngle = angle;
		ringRest += step;
		while (Math.abs(ringRest) >= DETENT_DEGREES - 0.001) {
			const clockwise = ringRest > 0;
			ringRest -= clockwise ? DETENT_DEGREES : -DETENT_DEGREES;
			turn(clockwise);
		}
	}
});

function release() {
	if (holding === "screen") {
		heldMove = null;
		contact.setAttribute("visibility", "hidden");
		send(["lift"]);
	}
	holding = null;
}

device.addEventListener("pointerup", release);
device.addEventListener("pointercancel", release);

function toggleLink() {
	linked = !linked;
	linkButton.setAttribute("aria-pressed", String(linked));
	send([linked ? "link up" : "link down"]);
}

device.addEventListener("keydown", (event) => {
	if (event.altKey || event.ctrlKey || event.metaKey) {
		return;
	}
	const turns = {
		ArrowRight: true,
		ArrowUp: true,
		ArrowLeft: false,
		ArrowDown: false,
	};
	const lines = { b: "press boot", p: "press power", t: "tilt" };
	if (event.key in turns) {
		event.preventDefault();
		turn(turns[event.key]);
	} else if (event.key === "l") {
		event.preventDefault();
		toggleLink();
	} else if (event.key in lines) {
		event.preventDefault();
		send([lines[event.key]]);
	}
});

for (const button of document.querySelectorAll("button[data-input]")) {
	button.addEventListener("click", () => {
		const line = button.dataset.input;
		if (line.startsWith("turn ")) {
			turnDial(line === "turn cw" ? DETENT_DEGREES : -DETENT_DEGREES);
		}
		send([line]);
	});
}
linkButton.addEventListener("click", toggleLink);

async function poll() {
	try {
		const response = await fetch(`/state?from=${nextLine}`);
		const state = await response.json();
		for (const line of state.lines) {
			const item = document.createElement("li");
			item.textContent = line;
			log.append(item);
		}
		while (log.childElementCount > SHOWN_LINES) {
			log.firstElementChild.remove();
		}
		if (state.lines.length > 0) {
			log.scrollTop = log.scrollHeight;
		}
		nextLine = state.next;
		if (state.frame !== shownFrame) {
			shownFrame = state.frame;
			frame.src = `/frame.png?frame=${shownFrame}`;
		}
		statusLine.textContent = "Connected to the simulator.";
	} catch {
		statusLine.textContent =
			"The simulator stopped, so the page shows its last state.";
	}
	setTimeout(poll, POLL_MS);
}

poll();
