// Input on the 3D canvas. One tool at a time has the pointer: the page's hands (turn the view,
// move and turn molecules by their nuclei) or the editor's. A tool is { down(e), move(e),
// up(e) }: move comes with the button up too (the tool shows what is under the cursor), and
// up also on pointercancel (e.type tells which). The wheel belongs to the view, whatever the
// tool. Below, what tools share: where the pointer is, and what is under it.
import { cameraBasis, project } from './render/fog.js';

export function createCanvasInput(canvas, { wheel }) {
  let tool = null;
  canvas.addEventListener('pointerdown', (e) => {
    try { canvas.setPointerCapture(e.pointerId); } catch {} // synthetic events in the checks have no real pointer
    tool?.down(e);
  });
  canvas.addEventListener('pointermove', (e) => tool?.move(e));
  canvas.addEventListener('pointerup', (e) => tool?.up(e));
  canvas.addEventListener('pointercancel', (e) => tool?.up(e));
  canvas.addEventListener('wheel', (e) => { e.preventDefault(); wheel(e); }, { passive: false });
  return {
    // hands the pointer to another tool
    use(next) {
      if (next === tool) return;
      tool = next;
      canvas.style.cursor = '';
    },
  };
}

// where a pointer event is on the canvas, CSS pixels from its top left corner
export function local(canvas, e) {
  const r = canvas.getBoundingClientRect();
  return [e.clientX - r.left, e.clientY - r.top];
}

// the point under (x, y) at distance `depth` in front of the camera
export function unproject(canvas, camera, x, y, depth) {
  const cam = cameraBasis(camera), h = canvas.clientHeight, u = (x - canvas.clientWidth / 2) / (h / 2), v = -(y - h / 2) / (h / 2);
  return [0, 1, 2].map((c) => cam.ro[c] + (cam.fw[c] * 2.3 + cam.rt[c] * u + cam.up[c] * v) * depth / 2.3);
}

// the nucleus (index into positions, flat xyz) nearest to (x, y) on the screen, within
// `radius` px; -1 if none
export function atomAt(canvas, camera, positions, x, y, radius = 28) {
  const w = canvas.clientWidth, h = canvas.clientHeight;
  let best = -1, bestD = radius;
  for (let k = 0; k < positions.length / 3; k++) {
    const [px, py] = project(positions.subarray(3 * k, 3 * k + 3), camera, w, h), d = Math.hypot(px - x, py - y);
    if (d < bestD) { bestD = d; best = k; }
  }
  return best;
}
