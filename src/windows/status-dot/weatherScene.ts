// Real-time animated atmospheric SVG weather scenes + crisp miniature forecast icons.
// Pure vector DOM creation (zero innerHTML string injection, zero emoji, GPU-composited transforms).

const SVG_NS = "http://www.w3.org/2000/svg";

export type WeatherCategory =
  | "clear"
  | "partly_cloudy"
  | "overcast"
  | "fog"
  | "rain"
  | "storm"
  | "snow";

export function classifyWmoCode(code: number): WeatherCategory {
  if (code === 0) return "clear";
  if (code === 1 || code === 2) return "partly_cloudy";
  if (code === 3) return "overcast";
  if (code === 45 || code === 48) return "fog";
  if ((code >= 51 && code <= 67) || (code >= 80 && code <= 82)) return "rain";
  if (code >= 95 && code <= 99) return "storm";
  if ((code >= 71 && code <= 77) || code === 85 || code === 86) return "snow";
  return "partly_cloudy";
}

export function isNightHour(date = new Date()): boolean {
  const h = date.getHours();
  return h < 6 || h >= 18;
}

function el<K extends keyof SVGElementTagNameMap>(
  tag: K,
  attrs: Record<string, string | number>,
): SVGElementTagNameMap[K] {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    node.setAttribute(k, String(v));
  }
  return node;
}

function addCloudPath(
  parent: SVGElement,
  tx: number,
  ty: number,
  scale: number,
  fill: string,
  opacity: number,
  cls: string,
) {
  const g = el("g", { class: cls });
  const inner = el("g", {
    transform: `translate(${tx} ${ty}) scale(${scale})`,
    opacity,
  });
  // Soft architectural multi-lobe cloud silhouette
  const path = el("path", {
    d: "M18 38h52a13 13 0 0 0 2-25.8A18 18 0 0 0 37.5 8 15 15 0 0 0 18 22a11 11 0 0 0 0 16Z",
    fill,
  });
  inner.appendChild(path);
  g.appendChild(inner);
  parent.appendChild(g);
}

/**
 * Renders a living, GPU-animated vector atmosphere for the Weather Hero canvas.
 */
export function renderLivingWeatherScene(
  host: HTMLElement,
  weatherCode: number,
  night = isNightHour(),
): { category: WeatherCategory; night: boolean } {
  const category = classifyWmoCode(weatherCode);
  const svg = el("svg", {
    class: "wx-scene-svg",
    viewBox: "0 0 432 148",
    preserveAspectRatio: "xMidYMid slice",
    "aria-hidden": "true",
  });

  // Subtle ambient horizon gradient (sky tone only — calm & editorial)
  const defs = el("defs", {});
  const skyGrad = el("linearGradient", {
    id: "wx-sky-grad",
    x1: "0%",
    y1: "0%",
    x2: "100%",
    y2: "100%",
  });

  const stops: [string, string][] = (() => {
    if (category === "storm") {
      return [
        ["0%", "#161820"],
        ["100%", "#0d0e13"],
      ];
    }
    if (category === "rain") {
      return night
        ? [
            ["0%", "#131820"],
            ["100%", "#0c0e12"],
          ]
        : [
            ["0%", "#1a222b"],
            ["100%", "#11141a"],
          ];
    }
    if (category === "clear") {
      return night
        ? [
            ["0%", "#121521"],
            ["100%", "#0b0c12"],
          ]
        : [
            ["0%", "#23211d"],
            ["100%", "#141418"],
          ];
    }
    return night
      ? [
          ["0%", "#14161e"],
          ["100%", "#0c0d11"],
        ]
      : [
          ["0%", "#1c1e24"],
          ["100%", "#121317"],
        ];
  })();

  for (const [offset, color] of stops) {
    skyGrad.appendChild(el("stop", { offset, "stop-color": color }));
  }
  defs.appendChild(skyGrad);
  svg.appendChild(defs);
  svg.appendChild(el("rect", { x: 0, y: 0, width: 432, height: 148, fill: "url(#wx-sky-grad)" }));

  // Celestial body (Sun by day, Crescent Moon + twinkling stars by night)
  if (category === "clear" || category === "partly_cloudy") {
    if (night) {
      const stars: [number, number, number, string][] = [
        [248, 26, 1.2, "wx-star s1"],
        [286, 18, 1.0, "wx-star s2"],
        [314, 38, 1.4, "wx-star s3"],
        [388, 22, 1.1, "wx-star s2"],
        [404, 54, 1.3, "wx-star s1"],
        [264, 58, 0.9, "wx-star s3"],
      ];
      for (const [cx, cy, r, cls] of stars) {
        svg.appendChild(el("circle", { cx, cy, r, fill: "#e6e8f0", class: cls }));
      }
      // Crisp Crescent Moon
      const moonGroup = el("g", { class: "wx-moon-float" });
      moonGroup.appendChild(
        el("path", {
          d: "M356 24a20 20 0 1 0 21 27 15.5 15.5 0 1 1-21-27Z",
          fill: "#e5e3dc",
          opacity: "0.9",
        }),
      );
      svg.appendChild(moonGroup);
    } else {
      // Soft Architectural Sun with gently breathing rings + rotating subtle rays
      const sunX = 354;
      const sunY = 44;
      svg.appendChild(
        el("circle", {
          cx: sunX,
          cy: sunY,
          r: 34,
          fill: "#d4956a",
          opacity: "0.09",
          class: "wx-sun-ring",
        }),
      );
      svg.appendChild(
        el("circle", {
          cx: sunX,
          cy: sunY,
          r: 23,
          fill: "#d4956a",
          opacity: "0.14",
          class: "wx-sun-ring-inner",
        }),
      );
      const rayGroup = el("g", {
        class: "wx-sun-rays",
        style: `transform-origin: ${sunX}px ${sunY}px`,
      });
      for (let i = 0; i < 8; i++) {
        const deg = i * 45;
        rayGroup.appendChild(
          el("line", {
            x1: sunX,
            y1: sunY - 24,
            x2: sunX,
            y2: sunY - 29,
            stroke: "#e2b086",
            "stroke-width": 1.6,
            "stroke-linecap": "round",
            opacity: "0.55",
            transform: `rotate(${deg} ${sunX} ${sunY})`,
          }),
        );
      }
      svg.appendChild(rayGroup);
      svg.appendChild(
        el("circle", { cx: sunX, cy: sunY, r: 15, fill: "#e6b88e", opacity: "0.92" }),
      );
    }
  }

  // Layered drifting clouds
  if (category === "partly_cloudy") {
    addCloudPath(svg, 252, 34, 1.05, "#e6e8ee", 0.16, "wx-cloud-slow");
    addCloudPath(svg, 312, 46, 1.25, "#f0efe9", 0.28, "wx-cloud-fast");
  } else if (category === "overcast") {
    addCloudPath(svg, 210, 22, 1.15, "#d8dce4", 0.14, "wx-cloud-slow");
    addCloudPath(svg, 286, 32, 1.38, "#e6e8ee", 0.22, "wx-cloud-fast");
    addCloudPath(svg, 336, 56, 1.0, "#cfd4de", 0.16, "wx-cloud-mid");
  } else if (category === "rain" || category === "storm") {
    addCloudPath(svg, 222, 14, 1.25, "#aeb6c4", 0.18, "wx-cloud-slow");
    addCloudPath(svg, 294, 20, 1.45, "#c5cdd9", 0.26, "wx-cloud-mid");

    // Animated diagonal rain streaks
    const rainGroup = el("g", { class: "wx-rain-layer" });
    const drops: [number, number, number, string][] = [
      [246, 62, 14, "wx-drop d1"],
      [268, 58, 18, "wx-drop d2"],
      [292, 66, 15, "wx-drop d3"],
      [314, 56, 20, "wx-drop d4"],
      [338, 64, 16, "wx-drop d1"],
      [360, 58, 19, "wx-drop d2"],
      [382, 66, 14, "wx-drop d3"],
      [402, 60, 17, "wx-drop d4"],
      [256, 84, 16, "wx-drop d3"],
      [284, 80, 14, "wx-drop d1"],
      [326, 82, 18, "wx-drop d2"],
      [352, 84, 15, "wx-drop d4"],
      [374, 80, 17, "wx-drop d1"],
    ];
    for (const [x, y, len, cls] of drops) {
      rainGroup.appendChild(
        el("line", {
          x1: x,
          y1: y,
          x2: x - 4,
          y2: y + len,
          stroke: "#8fb7c4",
          "stroke-width": 1.35,
          "stroke-linecap": "round",
          opacity: "0.52",
          class: cls,
        }),
      );
    }
    svg.appendChild(rainGroup);

    // Subtle realistic periodic lightning bolt for thunderstorm
    if (category === "storm") {
      svg.appendChild(
        el("polygon", {
          points: "344,54 333,78 342,78 335,102 356,72 346,72 352,54",
          fill: "#f0d49c",
          class: "wx-bolt",
        }),
      );
    }
  } else if (category === "fog") {
    const bands: [number, number, number, string][] = [
      [220, 42, 168, "wx-fog f1"],
      [246, 60, 156, "wx-fog f2"],
      [230, 78, 174, "wx-fog f3"],
    ];
    for (const [x, y, w, cls] of bands) {
      svg.appendChild(
        el("rect", {
          x,
          y,
          width: w,
          height: 5,
          rx: 2.5,
          fill: "#d4d8e0",
          opacity: "0.22",
          class: cls,
        }),
      );
    }
  } else if (category === "snow") {
    addCloudPath(svg, 260, 16, 1.32, "#e5e8ef", 0.24, "wx-cloud-slow");
    const flakes: [number, number, number, string][] = [
      [268, 66, 2.2, "wx-flake k1"],
      [298, 72, 1.8, "wx-flake k2"],
      [326, 64, 2.5, "wx-flake k3"],
      [356, 70, 1.9, "wx-flake k1"],
      [382, 66, 2.2, "wx-flake k2"],
      [310, 92, 1.7, "wx-flake k3"],
      [344, 96, 2.1, "wx-flake k2"],
    ];
    for (const [cx, cy, r, cls] of flakes) {
      svg.appendChild(el("circle", { cx, cy, r, fill: "#eceef4", opacity: "0.72", class: cls }));
    }
  }

  host.replaceChildren(svg);
  return { category, night };
}

/**
 * Crisp 1.5px-stroke miniature SVG weather icon for forecast cards and collapsed Notch.
 */
export function makeMiniWeatherIcon(code: number, size = 14, night = false): SVGSVGElement {
  const cat = classifyWmoCode(code);
  const svg = el("svg", {
    width: size,
    height: size,
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    "stroke-width": 1.65,
    "stroke-linecap": "round",
    "stroke-linejoin": "round",
    "aria-hidden": "true",
  });

  if (cat === "clear") {
    if (night) {
      svg.appendChild(el("path", { d: "M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79Z" }));
    } else {
      svg.appendChild(el("circle", { cx: 12, cy: 12, r: 4 }));
      svg.appendChild(
        el("path", {
          d: "M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41",
        }),
      );
    }
    return svg;
  }

  if (cat === "partly_cloudy") {
    svg.appendChild(el("path", { d: "M12 2v2M4.93 4.93l1.41 1.41M20 12h2M17.66 6.34l1.41-1.41" }));
    svg.appendChild(el("path", { d: "M15.5 11a4 4 0 0 0-7-2.6" }));
    svg.appendChild(el("path", { d: "M6.5 19h11a3.5 3.5 0 0 0 .5-6.96A5 5 0 0 0 8.3 10.5 3.5 3.5 0 0 0 6.5 19Z" }));
    return svg;
  }

  if (cat === "rain") {
    svg.appendChild(el("path", { d: "M4 14.9A7 7 0 1 1 15.7 8h1.8a4.5 4.5 0 0 1 2.5 8.2" }));
    svg.appendChild(el("path", { d: "M8 19v2M12 19v2M16 19v2" }));
    return svg;
  }

  if (cat === "storm") {
    svg.appendChild(el("path", { d: "M6 16.3A4.5 4.5 0 0 1 6.7 8a6 6 0 0 1 11.4 1.2A4 4 0 0 1 18 17" }));
    svg.appendChild(el("polyline", { points: "13 12 10 17 14 17 11 22" }));
    return svg;
  }

  if (cat === "fog") {
    svg.appendChild(el("path", { d: "M4 10h16M2 14h18M5 18h14" }));
    return svg;
  }

  if (cat === "snow") {
    svg.appendChild(el("path", { d: "M4 14.9A7 7 0 1 1 15.7 8h1.8a4.5 4.5 0 0 1 2.5 8.2" }));
    svg.appendChild(el("path", { d: "M8 19h.01M12 20h.01M16 19h.01" }));
    return svg;
  }

  // Overcast
  svg.appendChild(el("path", { d: "M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z" }));
  return svg;
}
