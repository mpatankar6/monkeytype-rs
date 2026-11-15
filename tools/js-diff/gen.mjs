// Differential fixtures: runs the REAL upstream JavaScript on randomized inputs
// and records the outputs, so the Rust port can be checked bit-for-bit.
//
// usage: node tools/js-diff/gen.mjs <monkeytype-checkout> <hangul.js> <out.json>
//
// The monkeytype checkout must be at the commit in UPSTREAM_COMMIT, and
// hangul.js must be hangul-js 0.2.6 (the version upstream depends on).
// Floats are stored as 16-hex-digit IEEE-754 bit patterns so nothing is lost.

import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import vm from "node:vm";

const [checkout, hangulPath, outPath] = process.argv.slice(2);
if (!checkout || !hangulPath || !outPath) {
  console.error("usage: node gen.mjs <monkeytype-checkout> <hangul.js> <out.json>");
  process.exit(2);
}

const numbers = await import(
  pathToFileURL(resolve(checkout, "packages/util/src/numbers.ts")).href
);

// hangul.js is a UMD bundle; evaluate it in a sandbox and take its export.
const sandbox = { module: { exports: {} }, window: {} };
sandbox.exports = sandbox.module.exports;
vm.runInNewContext(readFileSync(hangulPath, "utf8"), sandbox);
const Hangul = sandbox.module.exports.disassemble ? sandbox.module.exports : sandbox.window.Hangul;

// deterministic PRNG (mulberry32) so fixtures are reproducible
let seed = 0x5eed1234;
function rand() {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const pick = (arr) => arr[Math.floor(rand() * arr.length)];

const buf = new DataView(new ArrayBuffer(8));
function bits(x) {
  buf.setFloat64(0, x);
  return buf.getBigUint64(0).toString(16).padStart(16, "0");
}

// interesting doubles: exact ties, near-ties, typical wpm/ms magnitudes
function sample() {
  switch (Math.floor(rand() * 6)) {
    case 0: return Math.floor(rand() * 2000 - 1000) + 0.5; // exact .5 ties
    case 1: return (Math.floor(rand() * 200000 - 100000) + 0.5) / 100; // x.xx5
    case 2: return (Math.floor(rand() * 200000) + 0.5) / 1000; // x.xxx5
    case 3: return rand() * 300; // wpm-ish
    case 4: return (rand() - 0.5) * 1e6; // ms-ish
    default: return pick([0, -0, 1, -1, 0.1, 0.2, 0.3, 1.005, 2.675, 1.255, 8.345, 0.49999999999999994]);
  }
}

const rounding = [];
for (let i = 0; i < 4000; i++) {
  const x = sample();
  rounding.push({
    x: bits(x),
    mathRound: bits(Math.round(x)),
    roundTo1: bits(numbers.roundTo1(x)),
    roundTo2: bits(numbers.roundTo2(x)),
    toFixed3: x.toFixed(3),
    toFixed2: x.toFixed(2),
  });
}

const arrays = [];
for (let i = 0; i < 1500; i++) {
  const n = Math.floor(rand() * 40); // includes empty arrays
  const base = rand() * 200;
  const arr = Array.from({ length: n }, () => Math.round(base + (rand() - 0.5) * base));
  const sd = numbers.stdDev(arr);
  const m = numbers.mean(arr);
  arrays.push({
    values: arr.map(bits),
    mean: bits(m),
    stdDev: bits(sd),
    kogasa: bits(numbers.kogasa(sd / m)),
    consistency: bits(numbers.roundTo2(numbers.kogasa(sd / m))),
  });
}

const kogasa = [];
for (let i = 0; i < 1500; i++) {
  const cov = pick([rand(), rand() * 3, rand() * 0.1, 0, NaN, Infinity]);
  kogasa.push({ cov: bits(cov), out: bits(numbers.kogasa(cov)) });
}

const SYLLABLE = () => String.fromCharCode(0xac00 + Math.floor(rand() * 11172));
const JAMO = () => String.fromCharCode(0x3131 + Math.floor(rand() * 51)); // ㄱ..ㅣ
const OTHER = () => pick(["a", "Z", " ", "1", "\0", "é", "😀", "　", "ᄀ", "ᅡ"]);
const hangul = [];
for (let i = 0; i < 3000; i++) {
  const len = Math.floor(rand() * 8);
  let s = "";
  for (let j = 0; j < len; j++) s += pick([SYLLABLE, SYLLABLE, JAMO, OTHER])();
  hangul.push({ input: s, out: Hangul.disassemble(s).join("") });
}

writeFileSync(
  outPath,
  JSON.stringify({ upstreamCommit: process.env.UPSTREAM_COMMIT ?? null, rounding, arrays, kogasa, hangul }),
);
console.log(
  `wrote ${outPath}: ${rounding.length} rounding, ${arrays.length} arrays, ${kogasa.length} kogasa, ${hangul.length} hangul`,
);
