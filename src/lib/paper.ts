// L'avion en papier : une feuille se plie, s'envole, et se déplie à l'arrivée.
//
// Tout est fait de quelques facettes dont on déplace les sommets. Comme pour la
// grande scène, rien n'est calculé quand rien ne bouge.

export type PaperParts = {
  root: SVGGElement;
  shadow: SVGPathElement;
  /** Ailes gauche et droite, puis rabats gauche et droit. */
  faces: SVGPathElement[];
  lines: SVGGElement;
  /** Tracés invisibles que suit l'avion. */
  out: SVGPathElement;
  in: SVGPathElement;
  dots: SVGCircleElement[];
};

type Point = [number, number];
type Scene = Generator<void, void, number>;

/** Taille de la carte où se pose le texte, partagée avec la page. */
export const CARD = { x: 200, y: 240, w: 252, h: 156 };
/** Le bouton d'où part la feuille. */
export const BUTTON = { x: 358, y: 498 };

const mix = (a: number, b: number, t: number) => a + (b - a) * t;
const soft = (t: number) => t * t * (3 - 2 * t);
const out = (t: number) => 1 - (1 - t) ** 3;
const pop = (t: number) => 1 + 2.2 * (t - 1) ** 3 + 1.2 * (t - 1) ** 2;
const between = (t: number, a: number, b: number) => Math.min(1, Math.max(0, (t - a) / (b - a)));

const SHEET = { w: 19, h: 25 };
const GAP = 13;

export class Paper {
  private at = { x: 0, y: 0, angle: 0, scale: 0, roll: 1, alpha: 1 };
  private half = { ...SHEET };
  /** 0 : feuille à plat ; 1 : coins rabattus ; 2 : avion. */
  private fold = 0;
  private trail: { path: SVGPathElement; s: number; alpha: number } | null = null;
  private scene: Scene | null = null;
  private frame = 0;
  private last = 0;
  private answer: boolean | null = null;

  constructor(
    private parts: PaperParts,
    private reduced: () => boolean,
  ) {
    document.addEventListener("visibilitychange", this.wake);
    this.draw();
  }

  destroy() {
    cancelAnimationFrame(this.frame);
    document.removeEventListener("visibilitychange", this.wake);
  }

  /** La feuille sort du bouton et se plie. Elle ne part qu'une fois le texte arrivé. */
  send(done: (ok: boolean) => void) {
    this.answer = null;
    this.play(this.leaving(done));
  }

  sent(ok: boolean) {
    this.answer = ok;
  }

  receive(landed: () => void) {
    this.play(this.arriving(landed));
  }

  hide() {
    this.scene = null;
    this.at.scale = 0;
    this.trail = null;
    this.draw();
  }

  // ---- Scènes -------------------------------------------------------------

  private *leaving(done: (ok: boolean) => void): Scene {
    const a = this.at;
    const start = this.parts.out.getPointAtLength(0);
    const rest = this.heading(this.parts.out, 0);
    Object.assign(this.half, SHEET);
    Object.assign(a, { ...BUTTON, angle: 0, scale: 0, roll: 1, alpha: 1 });
    this.fold = 0;
    this.trail = null;
    if (this.reduced()) {
      while (this.answer === null) yield;
      return done(this.answer);
    }
    yield* this.tween(0.34, (t) => {
      a.scale = mix(0.3, 1.25, pop(t));
      a.x = mix(BUTTON.x, start.x, soft(t));
      a.y = mix(BUTTON.y, start.y, out(t));
      a.angle = Math.sin(Math.PI * t) * -10;
    });
    yield* this.tween(0.5, (t) => {
      this.folding(t);
      a.angle = mix(0, rest, soft(between(t, 0.55, 1)));
    });
    // Le réseau répond presque toujours avant la fin du pliage.
    for (let t = 0; this.answer === null; ) {
      t += yield;
      a.y = start.y + Math.sin(t * 5) * 3;
    }
    if (!this.answer) {
      // Pas parti : l'avion pique du nez et retombe vers le bouton.
      const from = { ...a };
      yield* this.tween(0.6, (t) => {
        a.x = mix(from.x, BUTTON.x, soft(t));
        a.y = mix(from.y, BUTTON.y, t * t) - Math.sin(Math.PI * t) * 30;
        a.angle = mix(from.angle, 170, soft(t));
        a.scale = mix(1.25, 0.4, between(t, 0.5, 1));
        a.alpha = 1 - between(t, 0.75, 1);
      });
      this.hide();
      return done(false);
    }
    yield* this.along(this.parts.out, 1.15, (t) => (t < 0.18 ? 1.6 * t * t : 0.0518 + 0.576 * (t - 0.18) + 0.706 * (t - 0.18) ** 2), 1.25, 0.8);
    this.at.scale = 0;
    yield* this.fade();
    this.hide();
    done(true);
  }

  private *arriving(landed: () => void): Scene {
    const a = this.at;
    Object.assign(this.half, SHEET);
    Object.assign(a, { x: -60, y: 100, angle: 90, scale: 0.8, roll: 1, alpha: 1 });
    this.fold = 2;
    if (this.reduced()) {
      a.scale = 0;
      return landed();
    }
    yield* this.along(this.parts.in, 1.25, (t) => 1 - (1 - t) ** 1.9, 0.8, 1.25);
    const from = { ...a };
    // Il se redresse, se déplie, puis la feuille grandit jusqu'à sa carte.
    const unfold = this.tween(0.52, (t) => {
      a.angle = mix(from.angle, 0, soft(between(t, 0, 0.5)));
      a.x = mix(from.x, CARD.x, soft(t));
      a.y = mix(from.y, CARD.y, soft(t));
      this.folding(1 - t);
    });
    yield* this.together(unfold, this.fade());
    yield* this.tween(0.3, (t) => {
      const k = pop(t);
      this.half.w = mix(SHEET.w, CARD.w / 2, k);
      this.half.h = mix(SHEET.h, CARD.h / 2, k);
      a.scale = mix(from.scale, 1, soft(t));
      a.roll = 1;
    });
    landed();
    // La vraie carte vient de prendre exactement cette place.
    yield* this.tween(0.12, (t) => (a.alpha = 1 - t));
    this.hide();
  }

  // ---- Briques -------------------------------------------------------------

  /** Coins rabattus, feuille pliée en deux, ailes ouvertes. */
  private folding(t: number) {
    this.fold = soft(between(t, 0, 0.45)) + soft(between(t, 0.5, 1));
    // Vue de face, la feuille pliée en deux est presque une ligne.
    const half = between(t, 0.5, 1);
    this.at.roll = 1 - 0.72 * Math.sin(Math.PI * half);
  }

  private heading(path: SVGPathElement, s: number) {
    const a = path.getPointAtLength(s);
    const b = path.getPointAtLength(s + 2);
    return (Math.atan2(b.y - a.y, b.x - a.x) * 180) / Math.PI + 90;
  }

  private *along(path: SVGPathElement, seconds: number, ease: (t: number) => number, from: number, to: number): Scene {
    const a = this.at;
    const length = path.getTotalLength();
    let before = this.heading(path, 0);
    let angle = before;
    let bank = 0;
    this.trail = { path, s: 0, alpha: 1 };
    let last = 0;
    yield* this.tween(seconds, (t) => {
      const s = Math.min(length - 2.1, ease(t) * length);
      const p = path.getPointAtLength(s);
      const now = this.heading(path, s);
      const turn = ((now - before + 540) % 360) - 180;
      before = now;
      angle += turn;
      // Il s'incline dans les virages, comme un vrai.
      const dt = Math.max(0.001, (t - last) * seconds);
      last = t;
      bank += (Math.min(1, Math.abs(turn / dt) / 420) - bank) * Math.min(1, dt * 9);
      Object.assign(a, { x: p.x, y: p.y, angle, scale: mix(from, to, t), roll: 1 - 0.45 * bank });
      this.trail!.s = s;
    });
    a.angle = ((angle + 180) % 360) - 180;
  }

  private *fade(): Scene {
    yield* this.tween(0.45, (t) => {
      if (this.trail) this.trail.alpha = 1 - t;
    });
    this.trail = null;
  }

  private *tween(seconds: number, apply: (t: number) => void): Scene {
    for (let t = 0; t < seconds; ) {
      t += yield;
      apply(Math.min(1, t / seconds));
    }
  }

  private *together(...scenes: Scene[]): Scene {
    let live = scenes.filter((s) => !s.next(0).done);
    while (live.length) {
      const dt = yield;
      live = live.filter((s) => !s.next(dt).done);
    }
  }

  // ---- Boucle ----------------------------------------------------------------

  private play(scene: Scene) {
    this.scene = scene;
    if (scene.next().done && this.scene === scene) this.scene = null;
    this.draw();
    this.wake();
  }

  private wake = () => {
    cancelAnimationFrame(this.frame);
    if (!this.scene || document.hidden) return;
    this.last = performance.now();
    this.frame = requestAnimationFrame(this.step);
  };

  private step = (now: number) => {
    const dt = Math.min(0.1, Math.max(0, (now - this.last) / 1000));
    this.last = now;
    const scene = this.scene;
    if (scene && scene.next(dt).done && this.scene === scene) this.scene = null;
    this.draw();
    if (this.scene) this.frame = requestAnimationFrame(this.step);
  };

  private draw() {
    const { parts, at, half, fold } = this;
    parts.root.style.opacity = at.scale > 0 ? String(at.alpha) : "0";
    if (at.scale > 0) {
      const where = (dx: number, dy: number) =>
        `translate(${at.x + dx} ${at.y + dy}) rotate(${at.angle}) scale(${at.scale * at.roll} ${at.scale})`;
      const { w, h } = half;
      const corners = Math.min(1, fold);
      const wings = Math.max(0, fold - 1);
      const p = (flat: Point, plane: Point): Point => [mix(flat[0], plane[0], wings), mix(flat[1], plane[1], wings)];
      // Chaque moitié : nez, coin de l'aile, bout de l'aile, queue. Tant que les
      // coins ne sont pas rabattus, le coin de la feuille reste dans l'angle.
      const side = (k: 1 | -1) => {
        const nose = p([0, -h], [0, -29]);
        const edge = p([k * w, -h + w], [k * 11, -2]);
        const tip = p([k * w, h], [k * 23, 25]);
        const tail = p([0, h], [0, 15]);
        const corner = p([mix(k * w, 0, corners), mix(-h, -h + w, corners)], [k * 6, 22]);
        const pivot = p([k * w, -h + w], [0, 15]);
        return { wing: [nose, edge, tip, tail], flap: [nose, pivot, corner] };
      };
      const d = (points: Point[]) => "M" + points.map(([x, y]) => `${x.toFixed(2)} ${y.toFixed(2)}`).join("L") + "Z";
      const left = side(-1);
      const right = side(1);
      const shapes = [left.wing, right.wing, left.flap, right.flap];
      parts.faces.forEach((f, i) => f.setAttribute("d", d(shapes[i])));
      parts.root.setAttribute("transform", where(0, 0));
      parts.shadow.setAttribute("d", d(left.wing) + d(right.wing) + d(left.flap) + d(right.flap));
      parts.shadow.setAttribute("transform", where(5, 9));
      parts.shadow.style.opacity = String(0.16 * at.alpha);
      // À plat, une seule feuille blanche ; plié, chaque facette prend sa lumière.
      parts.root.style.setProperty("--fold", String(Math.min(1, fold)));
      parts.lines.style.opacity = String(w > SHEET.w + 1 ? 0 : 1 - between(fold, 0, 0.5));
    } else {
      parts.shadow.style.opacity = "0";
    }

    const trail = this.trail;
    parts.dots.forEach((dot, i) => {
      const s = trail ? (Math.floor(trail.s / GAP) - 1 - i) * GAP : -1;
      if (!trail || s < 0) return void (dot.style.opacity = "0");
      const q = trail.path.getPointAtLength(s);
      dot.setAttribute("cx", String(q.x));
      dot.setAttribute("cy", String(q.y));
      dot.style.opacity = String(Math.max(0, 1 - (trail.s - s) / (GAP * parts.dots.length)) * trail.alpha);
    });
  }
}
