// How much Rove blocked. Each column is a day, and its dots fall into place. A dot stands for `unit` files.
const DAYS = 30;
const ROWS = 14;
const GAP = 13;
const RADIUS = 5.5;
const UNITS = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000];
const PUSH = 60;
// Room under the columns for dots that the mouse pushes away.
const FLOOR = 20;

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
let mouse;
let last;

const columnWidth = () => graph.clientWidth / DAYS;
// The columns are at the bottom. The dots fall through the space above them, behind the text.
const top = () => graph.clientHeight - FLOOR - ROWS * GAP - 24;
const over = () => (mouse && mouse.y > top() ? Math.floor(mouse.x / columnWidth()) : -1);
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
  const falls = !still && (!unit || next === unit);
  unit = next;
  dots = days.flatMap(({ count }, column) =>
    Array.from({ length: Math.ceil(count / unit) }, (_, row) => {
      // The dot at the top is smaller when its files are not all there yet.
      const size = RADIUS * Math.sqrt(Math.min(1, count / unit - row));
      const dot = old.get(`${column} ${row}`);
      if (dot) return Object.assign(dot, { size });
      const { x, y } = place({ column, row });
      const wait = old.size ? 0 : column * 0.018 + row * 0.05;
      return { column, row, size, x, y: falls ? -RADIUS : y, vx: 0, vy: 0, falls, wait };
    }),
  );
  if (still) shown = goal;
  tell();
  wake();
}

function tell() {
  const day = days[over()];
  label.textContent = day ? `${long.format(day.date)}: ${number.format(day.count)}` : short.format(days[0].date);
}

function move(dot, time) {
  if (dot.wait > 0) {
    dot.wait -= time;
    return true;
  }
  const { x, y } = place(dot);
  if (dot.falls) {
    dot.x = x;
    dot.vy += 2600 * time;
    dot.y += dot.vy * time;
    if (dot.y < y) return true;
    dot.y = y;
    dot.vy *= -0.32;
    dot.falls = dot.vy < -40;
    return true;
  }
  let ax = (x - dot.x) * 220 - dot.vx * 18;
  let ay = (y - dot.y) * 220 - dot.vy * 18;
  if (mouse && !still) {
    const dx = dot.x - mouse.x;
    const dy = dot.y - mouse.y;
    const far = Math.hypot(dx, dy) || 1;
    if (far < PUSH) {
      const force = (1 - far / PUSH) * 5200;
      ax += (dx / far) * force;
      ay += (dy / far) * force;
    }
  }
  dot.vx += ax * time;
  dot.vy += ay * time;
  dot.x += dot.vx * time;
  dot.y += dot.vy * time;
  return Math.hypot(dot.vx, dot.vy) > 1 || Math.hypot(x - dot.x, y - dot.y) > 0.2;
}

function draw(now) {
  const time = Math.min(0.02, (now - last) / 1000);
  last = now;
  let moves = false;
  for (const dot of dots) if (move(dot, time)) moves = true;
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
  const chosen = over();
  const circle = (x, y, size, fill) => {
    pen.fillStyle = fill;
    pen.beginPath();
    pen.arc(x, y, size, 0, 2 * Math.PI);
    pen.fill();
  };
  days.forEach(({ count }, column) => {
    const { x, y } = place({ column, row: 0 });
    if (!count) circle(x, y, 2, column === chosen ? bright : empty);
  });
  for (const { x, y, size, column, wait } of dots) if (wait <= 0) circle(x, y, size, column === chosen ? bright : color);
  last = moves ? now : undefined;
  if (moves) requestAnimationFrame(draw);
}

// It draws only while something moves.
function wake() {
  if (last !== undefined) return;
  last = performance.now();
  requestAnimationFrame(draw);
}

addEventListener("pointermove", ({ clientX, clientY }) => {
  const { x, y } = graph.getBoundingClientRect();
  mouse = { x: clientX - x, y: clientY - y };
  tell();
  wake();
});
document.documentElement.addEventListener("pointerleave", () => {
  mouse = undefined;
  tell();
  wake();
});
new ResizeObserver(() => {
  for (const dot of dots) if (!dot.falls) Object.assign(dot, place(dot));
  wake();
}).observe(graph);
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", wake);

const NOTHING = { total: 0, days: {} };
chrome.storage.onChanged.addListener(({ blocked }) => blocked && show(blocked.newValue));
show((await chrome.storage.local.get({ blocked: NOTHING })).blocked);
