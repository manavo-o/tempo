/* The stock Anki template calls this entry point with backend-rendered shape data. */
(() => {
  const number = (value, fallback = 0) => {
    const parsed = Number.parseFloat(value);
    return Number.isFinite(parsed) ? parsed : fallback;
  };

  function drawShape(context, shape, width, height, imgScale, border, fill) {
    const left = number(shape.left) * width;
    const top = number(shape.top) * height;
    context.save();
    context.translate(left, top);
    context.rotate(number(shape.angle) * 2 * Math.PI / 10000);
    context.fillStyle = fill;
    context.lineWidth = Math.max(number(border, 1), 0.1);
    const strokeColor = border
      .replace(/^[-.0-9]+(?:px)?\s+/, "")
      .replace(/^(?:solid|dashed|dotted|double|groove|ridge|inset|outset|none|hidden)\s+/i, "")
      .trim();
    context.strokeStyle = strokeColor || "#212121";
    context.beginPath();
    switch (shape.shape) {
      case "rect":
        context.rect(0, 0, number(shape.width) * width, number(shape.height) * height);
        break;
      case "ellipse": {
        const rx = Math.max(0, number(shape.rx) * width);
        const ry = Math.max(0, number(shape.ry) * height);
        context.ellipse(rx, ry, rx, ry, 0, 0, 2 * Math.PI);
        break;
      }
      case "polygon": {
        const points = (shape.points ?? "").trim().split(/\s+/)
          .map(pair => pair.split(",").map(value => Number.parseFloat(value)))
          .filter(([x, y]) => Number.isFinite(x) && Number.isFinite(y));
        if (points.length < 3) break;
        const minX = points.reduce((min, [x]) => Math.min(min, x), Infinity);
        const minY = points.reduce((min, [, y]) => Math.min(min, y), Infinity);
        points.forEach(([x, y], index) => {
          const draw = index === 0 ? context.moveTo : context.lineTo;
          draw.call(context, (x - minX) * width, (y - minY) * height);
        });
        context.closePath();
        break;
      }
      case "text": {
        const fontSize = Math.max(8, number(shape.fontSize, 20) * number(shape.scale, 1) * imgScale);
        const lines = (shape.text ?? "").split("\n");
        context.font = `${fontSize}px sans-serif`;
        context.textBaseline = "top";
        const textWidth = lines.reduce((max, line) => Math.max(max, context.measureText(line).width), 0);
        context.fillStyle = "#fff";
        context.fillRect(0, 0, textWidth + 8, lines.length * fontSize * 1.4 + 8);
        context.fillStyle = shape.fill || "#212121";
        lines.forEach((line, index) => context.fillText(line, 4, 4 + index * fontSize * 1.4));
        break;
      }
    }
    if (shape.shape !== "text") {
      context.fill();
      if (number(border, 1) > 0) context.stroke();
    }
    context.restore();
  }

  function setup() {
    const canvas = document.querySelector("#image-occlusion-canvas");
    const image = document.querySelector("#image-occlusion-container img");
    const context = canvas?.getContext("2d");
    if (!image || !context || canvas.dataset.tempoReady) return;
    canvas.dataset.tempoReady = "true";
    const shapes = [...document.querySelectorAll("div[data-shape]:is(.cloze,.cloze-inactive,.cloze-highlight)")];
    let masksVisible = true;

    function render() {
      const { width, height } = image.getBoundingClientRect();
      if (!width || !height) return;
      const imgScale = image.naturalWidth ? (width / image.naturalWidth) : 1;
      const scale = Math.min(devicePixelRatio, 2, 4096 / Math.max(width, height));
      canvas.width = Math.ceil(width * scale);
      canvas.height = Math.ceil(height * scale);
      context.setTransform(scale, 0, 0, scale, 0, 0);
      const css = getComputedStyle(canvas);
      const color = (name, fallback) => css.getPropertyValue(`--${name}-shape-color`).trim() || fallback;
      const border = name => css.getPropertyValue(`--${name}-shape-border`).trim() || "1px #212121";
      for (const element of shapes) {
        const shape = element.dataset;
        if (element.classList.contains("cloze")) {
          drawShape(context, shape, width, height, imgScale, border("active"), color("active", "#ff8e8e"));
        } else if (element.classList.contains("cloze-highlight")) {
          drawShape(context, shape, width, height, imgScale, border("highlight"), color("highlight", "transparent"));
        } else if (masksVisible && (shape.occludeinactive === "1" || shape.shape === "text")) {
          drawShape(context, shape, width, height, imgScale, border("inactive"), shape.fill || color("inactive", "#ffeba2"));
        }
      }
    }

    function initToggle() {
      const toggle = document.querySelector("#toggle");
      if (toggle && !toggle.dataset.tempoReady) {
        toggle.dataset.tempoReady = "true";
        toggle.hidden = !shapes.some(shape => shape.dataset.occludeinactive === "1");
        toggle.addEventListener("click", () => {
          masksVisible = !masksVisible;
          render();
        });
      }
    }

    if (document.readyState === "loading") {
      document.addEventListener("DOMContentLoaded", initToggle);
    } else {
      initToggle();
    }
    image.addEventListener("load", render);
    new ResizeObserver(render).observe(image);
    render();
  }

  window.anki ??= {};
  window.anki.imageOcclusion = { setup };
})();
