// Compare geometry exported by two DevTools consoles. This tool only reads
// JSON and never starts a browser or attaches to an existing session.
import {readFile} from "node:fs/promises";
const selectors = ["#topbar", ".left", ".pill", ".logoDot", ".btn", ".center", ".right",
                   "#clock", "#audioBtn", "#audioIconOn", "#settingsBtn", "#powerBtn", "#dock"];

function measure(selectors) {
    const boxes = {};
    for (const selector of selectors) {
        const node = document.querySelector(selector);
        if (!node) continue;
        const r = node.getBoundingClientRect();
        boxes[selector] = [Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)];
    }
    return JSON.stringify({width: innerWidth, height: innerHeight, boxes});
}

async function load(path) {
    const capture = JSON.parse(await readFile(path, "utf8"));
    if (!(capture.width > 0 && capture.height > 0 && capture.boxes))
        throw new Error("Missing viewport or boxes in " + path);
    for (const selector of selectors) {
        const box = capture.boxes[selector];
        if (!Array.isArray(box) || box.length !== 4 || !box.every(Number.isFinite))
            throw new Error("Missing or invalid " + selector + " in " + path);
    }
    return capture;
}

const [first, second] = process.argv.slice(2);
if (first === "--expression") {
    console.log("(" + measure.toString().replace(/\s+/g, " ") + ")(" + JSON.stringify(selectors) + ")");
} else if (first && second) {
    const surf = await load(first), reference = await load(second);
    if (surf.width !== reference.width || surf.height !== reference.height)
        throw new Error("Different CSS viewport dimensions");
    const delta = Object.fromEntries(selectors.map(s => [s,
        surf.boxes[s].map((n, i) => n - reference.boxes[s][i])]));
    console.log(JSON.stringify(delta, null, 2));
} else {
    throw new Error("Supply --expression or paths to the guest and reference JSON files");
}
