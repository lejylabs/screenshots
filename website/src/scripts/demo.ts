// A small web version of the capture overlay. It draws only after input; nothing runs while idle.
type Point = { x: number; y: number };
type Box = Point & { w: number; h: number };
type Tool = "rect" | "arrow" | "pen" | "step" | "pixelate" | "redact";
type Mark = { tool: Tool; color: string; from: Point; to: Point; path?: Point[] };

const SCENE: Box = { x: 0, y: 0, w: 1280, h: 760 };
/** The part of the scene that small screens show. */
const NARROW: Box = { x: 462, y: 78, w: 716, h: 564 };
/** The windows in scene.svg, topmost first. */
const WINDOWS: Box[] = [
  { x: 470, y: 86, w: 700, h: 548 },
  { x: 70, y: 110, w: 520, h: 470 },
];
/** Pixels of the copied picture for each unit of the scene. */
const SCALE = 2;
const MAX_POINTS = 2000;

const RED = "#ef4444";
const EXAMPLE_AREA: Box = { x: 482, y: 146, w: 676, h: 442 };
const EXAMPLE: Mark[] = [
  { tool: "redact", color: RED, from: { x: 572, y: 230 }, to: { x: 642, y: 253 } },
  { tool: "rect", color: RED, from: { x: 672, y: 373 }, to: { x: 804, y: 416 } },
  { tool: "arrow", color: RED, from: { x: 890, y: 492 }, to: { x: 812, y: 420 } },
  { tool: "step", color: RED, from: { x: 668, y: 548 }, to: { x: 668, y: 548 } },
  { tool: "step", color: RED, from: { x: 1012, y: 186 }, to: { x: 1012, y: 186 } },
];

const box = (a: Point, b: Point): Box => ({
  x: Math.min(a.x, b.x),
  y: Math.min(a.y, b.y),
  w: Math.abs(a.x - b.x),
  h: Math.abs(a.y - b.y),
});
const inside = (p: Point, b: Box) => p.x >= b.x && p.y >= b.y && p.x <= b.x + b.w && p.y <= b.y + b.h;
const distance = (a: Point, b: Point) => Math.hypot(a.x - b.x, a.y - b.y);
const clamp = (value: number, low: number, high: number) => Math.max(low, Math.min(high, value));

export async function startDemo(root: HTMLElement) {
  const find = <T extends HTMLElement>(selector: string) => root.querySelector<T>(selector)!;
  const picture = find<HTMLImageElement>("img");
  const canvas = find<HTMLCanvasElement>("canvas");
  const stage = find("[data-stage]");
  const outputs = find("[data-outputs]");
  const undo = find<HTMLButtonElement>("[data-undo]");
  const status = find("[data-status]");
  const hint = find("[data-hint]");
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  await picture.decode();
  const base = new OffscreenCanvas(SCENE.w * SCALE, SCENE.h * SCALE);
  base.getContext("2d")!.drawImage(picture, 0, 0, base.width, base.height);

  let area: Box | null = EXAMPLE_AREA;
  let marks: Mark[] = [...EXAMPLE];
  let tool: Tool = "rect";
  let color = RED;
  let pointer: Point | null = null;
  let drag: { from: Point; mark?: Mark; before: { area: Box | null; marks: Mark[] }; moved: boolean } | null = null;
  let view = SCENE;
  let queued = false;

  const drawBase = (to: CanvasRenderingContext2D, b: Box) =>
    to.drawImage(base, b.x * SCALE, b.y * SCALE, b.w * SCALE, b.h * SCALE, b.x, b.y, b.w, b.h);

  function drawMark(to: CanvasRenderingContext2D, mark: Mark, number: number) {
    const { from, to: end } = mark;
    const b = box(from, end);
    to.strokeStyle = to.fillStyle = mark.color;
    to.lineWidth = 3;
    to.lineCap = to.lineJoin = "round";
    to.beginPath();
    switch (mark.tool) {
      case "rect":
        to.lineJoin = "miter";
        to.strokeRect(b.x, b.y, b.w, b.h);
        break;
      case "redact":
        to.fillStyle = "#000";
        to.fillRect(b.x, b.y, b.w, b.h);
        break;
      case "pixelate": {
        if (b.w < 1 || b.h < 1) break;
        const small = new OffscreenCanvas(Math.ceil(b.w / 9), Math.ceil(b.h / 9));
        small
          .getContext("2d")!
          .drawImage(base, b.x * SCALE, b.y * SCALE, b.w * SCALE, b.h * SCALE, 0, 0, small.width, small.height);
        to.imageSmoothingEnabled = false;
        to.drawImage(small, b.x, b.y, b.w, b.h);
        to.imageSmoothingEnabled = true;
        break;
      }
      case "pen":
        for (const p of mark.path ?? []) to.lineTo(p.x, p.y);
        to.stroke();
        break;
      case "arrow": {
        const angle = Math.atan2(end.y - from.y, end.x - from.x);
        const head = Math.min(18, distance(from, end));
        const at = (turn: number, length: number): [number, number] => [
          end.x - length * Math.cos(angle + turn),
          end.y - length * Math.sin(angle + turn),
        ];
        to.moveTo(from.x, from.y);
        to.lineTo(...at(0, head * 0.7));
        to.stroke();
        to.beginPath();
        to.moveTo(end.x, end.y);
        to.lineTo(...at(0.42, head));
        to.lineTo(...at(-0.42, head));
        to.fill();
        break;
      }
      case "step":
        to.arc(from.x, from.y, 14, 0, Math.PI * 2);
        to.fill();
        to.fillStyle = "#fff";
        to.font = "700 16px 'Segoe UI', system-ui, sans-serif";
        to.textAlign = "center";
        to.textBaseline = "middle";
        to.fillText(String(number), from.x, from.y + 1);
        break;
    }
  }

  function drawPicture(to: CanvasRenderingContext2D, b: Box) {
    to.save();
    to.beginPath();
    to.rect(b.x, b.y, b.w, b.h);
    to.clip();
    drawBase(to, b);
    let step = 0;
    for (const mark of drag?.mark ? [...marks, drag.mark] : marks) {
      if (mark.tool === "step") step++;
      drawMark(to, mark, step);
    }
    to.restore();
  }

  /** The window under the pointer, or the whole screen. */
  const target = (p: Point) => WINDOWS.find((w) => inside(p, w)) ?? SCENE;

  function draw() {
    queued = false;
    const accent = getComputedStyle(root).getPropertyValue("--accent").trim();
    const zoom = canvas.width / view.w;
    /** One CSS pixel in units of the scene. */
    const px = view.w / canvas.clientWidth;
    ctx!.setTransform(zoom, 0, 0, zoom, -view.x * zoom, -view.y * zoom);
    drawBase(ctx!, SCENE);
    const shown = area ?? (pointer && target(pointer));
    ctx!.fillStyle = "rgb(0 0 0 / 0.55)";
    ctx!.fillRect(SCENE.x, SCENE.y, SCENE.w, SCENE.h);
    if (shown) {
      drawPicture(ctx!, shown);
      ctx!.strokeStyle = accent;
      ctx!.lineWidth = 2 * px;
      ctx!.strokeRect(shown.x, shown.y, shown.w, shown.h);
      label(`${Math.round(shown.w * SCALE)} × ${Math.round(shown.h * SCALE)}`, shown.x, shown.y, px, accent);
    }
    if (!area && pointer) magnifier(pointer, px, accent);
  }

  function label(text: string, x: number, y: number, px: number, accent: string) {
    ctx!.font = `600 ${12 * px}px 'Segoe UI', system-ui, sans-serif`;
    ctx!.textAlign = "left";
    ctx!.textBaseline = "middle";
    const w = ctx!.measureText(text).width + 12 * px;
    const h = 20 * px;
    const left = clamp(x, view.x, view.x + view.w - w);
    const top = y - h - 4 * px < view.y ? y + 4 * px : y - h - 4 * px;
    ctx!.fillStyle = "#16191e";
    ctx!.fillRect(left, top, w, h);
    ctx!.fillStyle = accent;
    ctx!.fillText(text, left + 6 * px, top + h / 2);
  }

  function magnifier(p: Point, px: number, accent: string) {
    const size = 112 * px;
    const cells = 15;
    const gap = 20 * px;
    const x = p.x + gap + size > view.x + view.w ? p.x - gap - size : p.x + gap;
    const y = p.y + gap + size > view.y + view.h ? p.y - gap - size : p.y + gap;
    const cell = size / cells;
    ctx!.fillStyle = "#16191e";
    ctx!.fillRect(x, y, size, size);
    ctx!.imageSmoothingEnabled = false;
    const left = Math.floor(p.x * SCALE) - 7;
    const top = Math.floor(p.y * SCALE) - 7;
    ctx!.drawImage(base, left, top, cells, cells, x, y, size, size);
    ctx!.imageSmoothingEnabled = true;
    ctx!.strokeStyle = accent;
    ctx!.lineWidth = 2 * px;
    ctx!.strokeRect(x, y, size, size);
    ctx!.strokeRect(x + 7 * cell, y + 7 * cell, cell, cell);
  }

  function redraw() {
    if (queued) return;
    queued = true;
    requestAnimationFrame(draw);
  }

  /** Brings the controls in line with the state. */
  function update() {
    root.dataset.state = drag ? "dragging" : area ? "editing" : "picking";
    undo.disabled = marks.length === 0;
    for (const button of outputs.querySelectorAll("button")) button.disabled = !area;
    hint.hidden = !!area;
    if (area) {
      const ratio = canvas.clientWidth / view.w;
      const bottom = (area.y + area.h - view.y) * ratio + 8;
      const right = (view.x + view.w - area.x - area.w) * ratio;
      outputs.style.top = `${Math.min(bottom, canvas.clientHeight - outputs.offsetHeight - 8)}px`;
      outputs.style.right = `${clamp(right, 8, Math.max(8, canvas.clientWidth - outputs.offsetWidth - 8))}px`;
    }
    redraw();
  }

  function resize() {
    view = canvas.clientWidth < 600 ? NARROW : SCENE;
    const density = Math.min(devicePixelRatio, 2);
    canvas.width = Math.round(canvas.clientWidth * density);
    canvas.height = Math.round(canvas.clientHeight * density);
    update();
    // The new size emptied the canvas; waiting for the next frame would flicker.
    draw();
  }

  function position(event: PointerEvent): Point {
    const bounds = canvas.getBoundingClientRect();
    return {
      x: clamp(view.x + ((event.clientX - bounds.left) / bounds.width) * view.w, view.x, view.x + view.w),
      y: clamp(view.y + ((event.clientY - bounds.top) / bounds.height) * view.h, view.y, view.y + view.h),
    };
  }

  function newCapture() {
    area = null;
    marks = [];
    status.textContent = "";
    update();
  }

  canvas.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || drag) return;
    canvas.focus({ preventScroll: true });
    canvas.setPointerCapture(event.pointerId);
    const from = position(event);
    const before = { area, marks };
    status.textContent = "";
    if (area && inside(from, area)) {
      const mark: Mark = { tool, color, from, to: from };
      if (tool === "pen") mark.path = [from];
      drag = { from, mark, before, moved: false };
    } else {
      // Outside the selection a new one begins.
      area = null;
      marks = [];
      pointer = from;
      drag = { from, before, moved: false };
    }
    update();
  });

  // Dragging must not mark the text of the page.
  canvas.addEventListener("mousedown", (event) => event.preventDefault());

  canvas.addEventListener("pointermove", (event) => {
    const at = position(event);
    if (event.pointerType === "mouse" || drag) pointer = at;
    if (drag) {
      if (distance(drag.from, at) > 4) drag.moved = true;
      const to = { ...at };
      if (event.shiftKey && drag.mark?.tool !== "pen" && drag.mark?.tool !== "arrow") {
        const side = Math.min(Math.abs(at.x - drag.from.x), Math.abs(at.y - drag.from.y));
        to.x = drag.from.x + Math.sign(at.x - drag.from.x) * side;
        to.y = drag.from.y + Math.sign(at.y - drag.from.y) * side;
      }
      if (drag.mark?.path && drag.mark.path.length < MAX_POINTS) drag.mark.path.push(at);
      if (drag.mark?.tool === "step") drag.mark.from = at;
      if (drag.mark) drag.mark.to = to;
      else if (drag.moved) area = box(drag.from, to);
    }
    if (drag || !area) redraw();
  });

  canvas.addEventListener("pointerup", () => {
    if (!drag) return;
    const { mark, moved, from } = drag;
    drag = null;
    if (mark) {
      if (moved || mark.tool === "step") marks = [...marks, mark];
    } else if (!moved || !area || area.w < 4 || area.h < 4) {
      const whole = target(from);
      const right = Math.min(whole.x + whole.w, view.x + view.w);
      const bottom = Math.min(whole.y + whole.h, view.y + view.h);
      const x = Math.max(whole.x, view.x);
      const y = Math.max(whole.y, view.y);
      area = { x, y, w: right - x, h: bottom - y };
    }
    update();
  });

  // Scrolling the page by touch takes the pointer away.
  canvas.addEventListener("pointercancel", () => {
    if (!drag) return;
    ({ area, marks } = drag.before);
    drag = null;
    update();
  });

  canvas.addEventListener("pointerleave", () => {
    if (drag) return;
    pointer = null;
    if (!area) redraw();
  });

  async function render(): Promise<Blob> {
    const b = area!;
    const out = document.createElement("canvas");
    out.width = Math.round(b.w * SCALE);
    out.height = Math.round(b.h * SCALE);
    const to = out.getContext("2d")!;
    to.setTransform(SCALE, 0, 0, SCALE, -b.x * SCALE, -b.y * SCALE);
    drawPicture(to, b);
    return new Promise((done, fail) => out.toBlob((blob) => (blob ? done(blob) : fail(new Error("No picture"))), "image/png"));
  }

  async function copy() {
    if (!area) return;
    try {
      // Safari wants the promise, not the finished picture.
      await navigator.clipboard.write([new ClipboardItem({ "image/png": render() })]);
      status.textContent = "Copied. Paste it into a chat, a mail or a document.";
    } catch {
      status.textContent = "This browser did not allow copying. Save the picture instead.";
    }
  }

  async function save() {
    if (!area) return;
    const url = URL.createObjectURL(await render());
    const link = document.createElement("a");
    link.href = url;
    link.download = "shotlet-demo.png";
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
    status.textContent = "Sent to your downloads.";
  }

  function takeBack() {
    marks = marks.slice(0, -1);
    update();
  }

  const press = (selector: string, chosen: Element) => {
    for (const button of root.querySelectorAll(selector)) button.setAttribute("aria-pressed", String(button === chosen));
  };
  root.addEventListener("click", (event) => {
    const button = (event.target as Element).closest<HTMLButtonElement>("button");
    if (!button) return;
    const { tool: nextTool, color: nextColor, action } = button.dataset;
    if (nextTool) {
      tool = nextTool as Tool;
      press("[data-tool]", button);
    } else if (nextColor) {
      color = nextColor;
      press("[data-color]", button);
    } else if (action === "new") newCapture();
    else if (action === "undo") takeBack();
    else if (action === "copy") void copy();
    else if (action === "save") void save();
  });
  root.addEventListener("keydown", (event) => {
    const command = event.ctrlKey || event.metaKey;
    if (event.key === "Escape" && !drag) newCapture();
    else if (command && event.key === "z" && !drag) takeBack();
    else if (command && event.key === "c" && !drag && getSelection()?.isCollapsed) void copy();
    else return;
    event.preventDefault();
  });

  root.dataset.ready = "";
  resize();
  new ResizeObserver(resize).observe(stage);
  // Another color theme changes the frame.
  document.addEventListener("themechange", redraw);
}
