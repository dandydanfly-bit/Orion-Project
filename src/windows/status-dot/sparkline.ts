// Interactive, smooth Bezier SVG sparkline chart for real-time CPU, GPU, and Temperature graphs.
// Zero external charting library — ~2 KB, GPU-friendly, supports live hover scrubbing.

const SVG_NS = "http://www.w3.org/2000/svg";

export interface SparklineOptions {
  host: HTMLElement;
  stroke: string;
  min: number;
  max: number;
  unit: string;
  maxPoints?: number;
  onHover?: (value: number | null) => void;
}

export class SparklineChart {
  private values: number[] = [];
  private readonly maxPoints: number;
  private readonly min: number;
  private readonly max: number;
  private readonly unit: string;
  private stroke: string;
  private readonly onHover?: (value: number | null) => void;

  private readonly w = 128;
  private readonly h = 44;
  private readonly padTop = 5;
  private readonly padBottom = 4;

  private readonly svg: SVGSVGElement;
  private readonly gradStopTop: SVGStopElement;
  private readonly areaPath: SVGPathElement;
  private readonly linePath: SVGPathElement;
  private readonly liveDot: SVGCircleElement;
  private readonly hoverLine: SVGLineElement;
  private readonly hoverDot: SVGCircleElement;
  private readonly gradId: string;

  constructor(opts: SparklineOptions) {
    this.maxPoints = opts.maxPoints ?? 28;
    this.min = opts.min;
    this.max = opts.max;
    this.unit = opts.unit;
    this.stroke = opts.stroke;
    this.onHover = opts.onHover;
    this.gradId = `sp-grad-${Math.random().toString(36).slice(2, 8)}`;

    this.svg = document.createElementNS(SVG_NS, "svg");
    this.svg.setAttribute("class", "spark-svg");
    this.svg.setAttribute("viewBox", `0 0 ${this.w} ${this.h}`);
    this.svg.setAttribute("preserveAspectRatio", "none");

    const defs = document.createElementNS(SVG_NS, "defs");
    const lg = document.createElementNS(SVG_NS, "linearGradient");
    lg.setAttribute("id", this.gradId);
    lg.setAttribute("x1", "0");
    lg.setAttribute("y1", "0");
    lg.setAttribute("x2", "0");
    lg.setAttribute("y2", "1");

    this.gradStopTop = document.createElementNS(SVG_NS, "stop");
    this.gradStopTop.setAttribute("offset", "0%");
    this.gradStopTop.setAttribute("stop-color", this.stroke);
    this.gradStopTop.setAttribute("stop-opacity", "0.22");

    const stopBot = document.createElementNS(SVG_NS, "stop");
    stopBot.setAttribute("offset", "100%");
    stopBot.setAttribute("stop-color", this.stroke);
    stopBot.setAttribute("stop-opacity", "0");

    lg.append(this.gradStopTop, stopBot);
    defs.appendChild(lg);
    this.svg.appendChild(defs);

    // Subtle mid-grid hairline
    const midLine = document.createElementNS(SVG_NS, "line");
    midLine.setAttribute("x1", "0");
    midLine.setAttribute("y1", String(this.h / 2));
    midLine.setAttribute("x2", String(this.w));
    midLine.setAttribute("y2", String(this.h / 2));
    midLine.setAttribute("stroke", "rgba(245, 244, 240, 0.06)");
    midLine.setAttribute("stroke-dasharray", "2 3");
    midLine.setAttribute("stroke-width", "1");
    this.svg.appendChild(midLine);

    this.areaPath = document.createElementNS(SVG_NS, "path");
    this.areaPath.setAttribute("fill", `url(#${this.gradId})`);
    this.svg.appendChild(this.areaPath);

    this.linePath = document.createElementNS(SVG_NS, "path");
    this.linePath.setAttribute("fill", "none");
    this.linePath.setAttribute("stroke", this.stroke);
    this.linePath.setAttribute("stroke-width", "1.65");
    this.linePath.setAttribute("stroke-linecap", "round");
    this.linePath.setAttribute("stroke-linejoin", "round");
    this.svg.appendChild(this.linePath);

    this.hoverLine = document.createElementNS(SVG_NS, "line");
    this.hoverLine.setAttribute("y1", "2");
    this.hoverLine.setAttribute("y2", String(this.h - 2));
    this.hoverLine.setAttribute("stroke", "rgba(245, 244, 240, 0.24)");
    this.hoverLine.setAttribute("stroke-width", "1");
    this.hoverLine.style.opacity = "0";
    this.svg.appendChild(this.hoverLine);

    this.liveDot = document.createElementNS(SVG_NS, "circle");
    this.liveDot.setAttribute("r", "2.4");
    this.liveDot.setAttribute("fill", this.stroke);
    this.liveDot.style.opacity = "0";
    this.svg.appendChild(this.liveDot);

    this.hoverDot = document.createElementNS(SVG_NS, "circle");
    this.hoverDot.setAttribute("r", "3");
    this.hoverDot.setAttribute("fill", "#f5f4f0");
    this.hoverDot.setAttribute("stroke", this.stroke);
    this.hoverDot.setAttribute("stroke-width", "1.5");
    this.hoverDot.style.opacity = "0";
    this.svg.appendChild(this.hoverDot);

    opts.host.replaceChildren(this.svg);
    this.bindHover(opts.host);
  }

  public setStroke(color: string) {
    if (this.stroke === color) return;
    this.stroke = color;
    this.linePath.setAttribute("stroke", color);
    this.liveDot.setAttribute("fill", color);
    this.hoverDot.setAttribute("stroke", color);
    this.gradStopTop.setAttribute("stop-color", color);
  }

  public push(rawVal: number) {
    if (!Number.isFinite(rawVal)) return;
    const clamped = Math.max(this.min, Math.min(this.max, rawVal));
    if (this.values.length === 0) {
      // Seed 2 identical initial samples so curve draws immediately on first frame
      this.values.push(clamped, clamped);
    } else {
      this.values.push(clamped);
    }
    if (this.values.length > this.maxPoints) {
      this.values.shift();
    }
    this.render();
  }

  private mapPoint(idx: number, val: number): [number, number] {
    const denom = Math.max(1, this.values.length - 1);
    const x = (idx / denom) * (this.w - 4) + 2;
    const norm = (val - this.min) / Math.max(1, this.max - this.min);
    const usableH = this.h - this.padTop - this.padBottom;
    const y = this.h - this.padBottom - norm * usableH;
    return [x, y];
  }

  private render() {
    if (this.values.length < 2) return;
    const pts = this.values.map((v, i) => this.mapPoint(i, v));

    // Smooth midpoint quadratic curve (zero overshoot artifacts!)
    let d = `M ${pts[0][0].toFixed(1)} ${pts[0][1].toFixed(1)}`;
    for (let i = 1; i < pts.length - 1; i++) {
      const mx = (pts[i][0] + pts[i + 1][0]) / 2;
      const my = (pts[i][1] + pts[i + 1][1]) / 2;
      d += ` Q ${pts[i][0].toFixed(1)} ${pts[i][1].toFixed(1)} ${mx.toFixed(1)} ${my.toFixed(1)}`;
    }
    const last = pts[pts.length - 1];
    d += ` L ${last[0].toFixed(1)} ${last[1].toFixed(1)}`;

    this.linePath.setAttribute("d", d);
    const areaD = `${d} L ${last[0].toFixed(1)} ${this.h} L ${pts[0][0].toFixed(1)} ${this.h} Z`;
    this.areaPath.setAttribute("d", areaD);

    this.liveDot.setAttribute("cx", last[0].toFixed(1));
    this.liveDot.setAttribute("cy", last[1].toFixed(1));
    this.liveDot.style.opacity = "1";
  }

  private bindHover(host: HTMLElement) {
    host.addEventListener("pointermove", (e) => {
      if (this.values.length < 2) return;
      const rect = host.getBoundingClientRect();
      if (rect.width <= 0) return;
      const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
      const idx = Math.round(ratio * (this.values.length - 1));
      const val = this.values[idx];
      const [x, y] = this.mapPoint(idx, val);

      this.hoverLine.setAttribute("x1", x.toFixed(1));
      this.hoverLine.setAttribute("x2", x.toFixed(1));
      this.hoverLine.style.opacity = "1";

      this.hoverDot.setAttribute("cx", x.toFixed(1));
      this.hoverDot.setAttribute("cy", y.toFixed(1));
      this.hoverDot.style.opacity = "1";
      this.liveDot.style.opacity = "0";
      host.title = `${val.toFixed(1)}${this.unit}`;
      this.onHover?.(val);
    });

    host.addEventListener("pointerleave", () => {
      this.hoverLine.style.opacity = "0";
      this.hoverDot.style.opacity = "0";
      if (this.values.length >= 2) this.liveDot.style.opacity = "1";
      this.onHover?.(null);
    });
  }
}
