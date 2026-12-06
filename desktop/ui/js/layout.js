// Draggable dividers between panels. Sizes are remembered per window.

/**
 * kind "v": a divider between columns that sets `target`'s width
 * (`invert` when the target is to the right of the divider).
 * kind "h": a divider between `target` and `opts.lower` in one column
 * that sets how the column's height is shared.
 */
export function splitter(kind, target, id, opts = {}) {
  const d = document.createElement("div");
  d.className = kind === "v" ? "split-v" : "split-h";
  d.title = "Drag to resize · double-click to reset";
  d.addEventListener("mousedown", (e) => {
    e.preventDefault();
    d.classList.add("dragging");
    document.body.classList.add(kind === "v" ? "resizing" : "resizing-h");
    const start = kind === "v" ? e.clientX : e.clientY;
    const w0 = target.getBoundingClientRect().width;
    const h0 = target.getBoundingClientRect().height;
    const total = kind === "h" ? h0 + opts.lower.getBoundingClientRect().height : 0;
    const move = (ev) => {
      if (kind === "v") {
        const dx = (ev.clientX - start) * (opts.invert ? -1 : 1);
        const w = Math.max(opts.min || 160, Math.min(opts.max || 600, w0 + dx));
        target.style.width = w + "px";
        localStorage.setItem("sontara.w." + id, String(Math.round(w)));
      } else {
        const h = Math.max(90, Math.min(total - 90, h0 + ev.clientY - start));
        const f = h / total;
        target.style.flex = `${f} 1 0`;
        opts.lower.style.flex = `${1 - f} 1 0`;
        localStorage.setItem("sontara.h." + id, f.toFixed(3));
      }
    };
    const up = () => {
      d.classList.remove("dragging");
      document.body.classList.remove("resizing", "resizing-h");
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  });
  d.addEventListener("dblclick", () => {
    if (kind === "v") {
      localStorage.removeItem("sontara.w." + id);
      target.style.width = (id === "left" ? 250 : 340) + "px";
    } else {
      localStorage.removeItem("sontara.h." + id);
      const f = id === "left" ? 0.62 : id === "center" ? 0.64 : 0.6;
      target.style.flex = `${f} 1 0`;
      opts.lower.style.flex = `${1 - f} 1 0`;
    }
  });
  return d;
}
