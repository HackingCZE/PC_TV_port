// A tap that waited too long here or in the network is dropped, see remote/taps.rs.
const tapLimit = TAP_LIMIT;
// performance.now() stands still while the phone sleeps, which the page is not always
// told. The time of day does not, so a change of the difference between them shows it.
const started = () => Date.now() - performance.now();
const slept = since => Math.abs(started() - since) > 250;
// How far the TV's clock is ahead of performance.now(), learned from its answers.
// It never answers before it was asked. So this is never too little, and no tap seems
// older than it is, not even where every trip is slow.
let clock;
function syncClock(time, sent, day) {
  if (!time) return;
  const at = performance.now(), trip = at - sent, ahead = time - sent;
  // The quickest trip knows best. A slower one replaces it as it gets older, or when
  // the two cannot both be right because a clock stood still or started again.
  if (!clock || slept(clock.day) || trip <= clock.trip + (at - clock.at) / 100 ||
      ahead - clock.ahead > trip + 20 || clock.ahead - ahead > clock.trip + 20) clock = {ahead, trip, at, day};
}
// The touchpad's own answers carry no time, so the clock needs a request now and then,
// and sooner after a slow one, which hides that much of a tap's delay.
const clockAged = () => !clock || slept(clock.day) ||
  performance.now() - clock.at > (clock.trip < 200 ? 60000 : 15000);

// Tells the TV when the tap was made. Zero is "not known".
const stamp = tap => clock && !slept(clock.day) ? Math.round(tap.made + clock.ahead) >>> 0 : 0;
const tooOld = tap => performance.now() - tap.made > tapLimit || slept(tap.day);

// Taps that have waited long enough for the page to say so.
let late = 0;
function newTap() {
  let shown = 0;
  const count = change => { shown += change; late += change; showStatus(); };
  const timer = setTimeout(count, 250, 1);
  return {made:performance.now(), day:started(), answered() { clearTimeout(timer); if (shown) count(-1); }};
}

// Touchpad moves are added up until they can be sent. A click keeps the moves made
// before it, so that it neither merges with another one nor lands somewhere else.
let motion, clicks = [];
function clearPad() {
  for (const click of clicks) click.answered();
  clicks = [];
  motion = {dx:0, dy:0, scroll:0};
}
clearPad();
function addClick() {
  clicks.push({...motion, ...newTap()});
  motion = {dx:0, dy:0, scroll:0};
}
function takeClick() {
  const click = clicks.shift(), next = clicks[0] || motion;
  for (const key of ["dx","dy","scroll"]) next[key] += click[key];
  return click;
}
function nextInput() {
  while (clicks.length && tooOld(clicks[0])) takeClick().answered();
  const next = clicks[0] || motion;
  const clamp = value => Math.max(-32767, Math.min(32767, Math.round(value)));
  const x = clamp(next.dx), y = clamp(next.dy), wheel = clamp(next.scroll);
  if (x || y) { next.dx -= x; next.dy -= y; return {kind:0, x, y}; }
  if (wheel) { next.scroll -= wheel; return {kind:1, x:0, y:wheel}; }
  return clicks.length ? {kind:2, tap:takeClick()} : null;
}
