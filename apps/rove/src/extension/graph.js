// How much Rove blocked. Each column is a day, and its dots grow in place. A dot stands for `unit` files.
const DAYS = 30;
const ROWS = 14;
const GAP = 13;
const RADIUS = 5.5;
const UNITS = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000];
const FLOOR = 8;
const GROW = 0.3;

const graph = document.getElementById("graph");
const total = document.getElementById("total");
const since = document.getElementById("since");
const label = document.getElementById("day");
const pen = graph.getContext("2d");
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
const number = new Intl.NumberFormat();
const long = new Intl.DateTimeFormat("en-GB", { weekday: "long", day: "numeric", month: "long" });
const short = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long" });

let days = [];
let dots = [];
let unit;
let shown = 0;
let goal = 0;
let chosen = -1;
let last;
// From 0 to 1: how far the other columns fade, and how much each column lights up.
let fade = 0;
const glow = Array(DAYS).fill(0);

const columnWidth = () => graph.clientWidth / DAYS;
const place = ({ column, row }) => ({
  x: (column + 0.5) * columnWidth(),
  y: graph.clientHeight - FLOOR - RADIUS - row * GAP,
});

function show({ total: all, since: first, days: counts }) {
  goal = all;
  if (first) since.textContent = `ads and trackers blocked since ${short.format(new Date(`${first}T12:00`))}`;
  days = Array.from({ length: DAYS }, (_, at) => {
    const date = new Date();
    date.setDate(date.getDate() - (DAYS - 1 - at));
    return { date, count: counts[date.toLocaleDateString("sv")] ?? 0 };
  });
  graph.ariaLabel = `Blocked in the last ${DAYS} days: ${number.format(days.reduce((sum, { count }) => sum + count, 0))}. Today: ${number.format(days.at(-1).count)}.`;
  const most = Math.max(...days.map(({ count }) => count));
  const next = UNITS.find((one) => most / one <= ROWS) ?? Math.ceil(most / ROWS);
  const old = next === unit ? new Map(dots.map((dot) => [`${dot.column} ${dot.row}`, dot])) : new Map();
  const grows = !still && (!unit || next === unit);
  unit = next;
  dots = days.flatMap(({ count }, column) =>
    Array.from({ length: Math.ceil(count / unit) }, (_, row) => {
      // The dot at the top is smaller when its files are not all there yet.
      const size = RADIUS * Math.sqrt(Math.min(1, count / unit - row));
      const dot = old.get(`${column} ${row}`);
      if (dot) return Object.assign(dot, { size });
      const wait = old.size ? 0 : column * 0.01 + row * 0.015;
      return { column, row, size, age: grows ? -wait : GROW };
    }),
  );
  if (still) shown = goal;
  tell();
  wake();
}

function tell() {
  const day = days[chosen];
  label.textContent = day ? `${long.format(day.date)}: ${number.format(day.count)}` : short.format(days[0].date);
}

function draw(now) {
  const time = Math.min(0.02, (now - last) / 1000);
  last = now;
  let moves = false;
  const follow = (from, to) => {
    if (still || Math.abs(to - from) < 0.01) return to;
    moves = true;
    return from + (to - from) * Math.min(1, time * 14);
  };
  fade = follow(fade, days[chosen] ? 1 : 0);
  glow.forEach((one, column) => (glow[column] = follow(one, column === chosen ? 1 : 0)));
  for (const dot of dots) {
    if (dot.age >= GROW) continue;
    dot.age += time;
    moves = true;
  }
  if (shown !== goal) {
    shown += Math.ceil((goal - shown) * Math.min(1, time * 6));
    moves = true;
  }
  total.textContent = number.format(shown);

  const scale = devicePixelRatio;
  const [width, height] = [Math.round(graph.clientWidth * scale), Math.round(graph.clientHeight * scale)];
  if (graph.width !== width || graph.height !== height) Object.assign(graph, { width, height });
  pen.setTransform(scale, 0, 0, scale, 0, 0);
  pen.clearRect(0, 0, graph.clientWidth, graph.clientHeight);
  const style = getComputedStyle(graph);
  const [color, bright, empty] = ["--foam", "--text", "--high"].map((name) => style.getPropertyValue(name));
  const circle = (x, y, size, fill, alpha) => {
    pen.globalAlpha = alpha;
    pen.fillStyle = fill;
    pen.beginPath();
    pen.arc(x, y, size, 0, 2 * Math.PI);
    pen.fill();
  };
  const paint = ({ column, row }, size, fill) => {
    const { x, y } = place({ column, row });
    circle(x, y, size, fill, 1 - 0.65 * fade * (1 - glow[column]));
    if (glow[column]) circle(x, y, size, bright, glow[column]);
  };
  days.forEach(({ count }, column) => {
    if (!count) paint({ column, row: 0 }, 2, empty);
  });
  for (const dot of dots) {
    const grown = 1 - (1 - Math.min(1, Math.max(0, dot.age / GROW))) ** 3;
    if (grown) paint(dot, (dot.size + 0.7 * glow[dot.column]) * grown, color);
  }
  last = moves ? now : undefined;
  if (moves) requestAnimationFrame(draw);
}

// It draws only while something moves.
function wake() {
  if (last !== undefined) return;
  last = performance.now();
  requestAnimationFrame(draw);
}

function choose(column) {
  if (column === chosen) return;
  chosen = column;
  tell();
  wake();
}

graph.addEventListener("pointermove", ({ offsetX }) => choose(Math.floor(offsetX / columnWidth())));
graph.addEventListener("pointerleave", () => choose(-1));
new ResizeObserver(wake).observe(graph);
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", wake);

const NOTHING = { total: 0, days: {} };
chrome.storage.onChanged.addListener(({ blocked }) => blocked && show(blocked.newValue));
show((await chrome.storage.local.get({ blocked: NOTHING })).blocked);
