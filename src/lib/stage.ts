// Toute la mise en scène : l'avion, le colis et son parachute.
//
// Chaque scène est un générateur qui avance d'une image à chaque `yield`. Elle
// part toujours des positions actuelles, donc on peut l'interrompre à tout
// moment. Rien ici n'influence le transfert : la scène ne fait que le suivre.

export type Parts = {
  /** Le dessin entier : 400 de large au milieu, et du ciel autour s'il y en a. */
  air: SVGSVGElement;
  plane: SVGGElement;
  body: SVGGElement;
  rope: SVGLineElement;
  parcel: SVGGElement;
  chute: SVGGElement;
  route: SVGPathElement;
  trail: SVGPathElement;
  inside: SVGGElement;
  flaps: SVGGElement;
  sheets: SVGGElement;
  sparks: SVGGElement;
};

type Scene = Generator<void, void, number>;
type Point = { x: number; y: number };

export const WIDTH = 400;
export const HEIGHT = 540;
/** Hauteur du centre d'un colis posé sur la colline. */
export const GROUND = 393;
const ROPE = 30;
const HALF = 20;
const PICKUP = 104;
/** Ouverture du colis : durée, et moment où les fichiers en sortent. */
const UNPACK = 1.55;
const POP_OUT = 0.38;

const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));
const mix = (a: number, b: number, t: number) => a + (b - a) * t;
const soft = (t: number) => t * t * (3 - 2 * t);
const out = (t: number) => 1 - (1 - t) ** 3;
const into = (t: number) => t * t;
/** Où en est l'étape qui va de `a` à `b`. */
const part = (t: number, a: number, b: number) => clamp((t - a) / (b - a), 0, 1);
const pop = (t: number) => 1 + 2.7 * (t - 1) ** 3 + 1.7 * (t - 1) ** 2;

export class Stage {
  private plane = { x: -90, y: 150, face: 1, tilt: 0 };
  private parcel = { x: 0, y: 0, angle: 0, scale: 0, squash: 0, alpha: 1 };
  private chute = { open: 0, alpha: 1, lean: 0 };
  private box = { open: 0, rise: 0, fade: 0, spark: 0 };
  private hung = false;
  private swing = { angle: 0, speed: 0, vx: 0, x: 0 };
  private routeFrom: Point | null = null;
  private routeTo: Point = { x: 0, y: 0 };

  private scene: Scene | null = null;
  private frame = 0;
  private last = 0;
  private clock = 0;
  private rate = 1;

  private progressValue = 0;
  private outcome: "done" | "failed" | null = null;
  private busy = false;

  /** Ce que l'écran a de plus que la scène, de chaque côté. */
  private get margin() {
    const app = this.parts.air.closest<HTMLElement>("#app.fit");
    return Math.max(0, ((app ?? this.parts.air).clientWidth - WIDTH) / 2);
  }

  /** Juste hors de l'écran, à gauche et à droite. */
  private get west() {
    return -90 - this.margin;
  }

  private get east() {
    return WIDTH + 90 + this.margin;
  }

  /** Plus l'écran est large, plus la traversée dure. */
  private get far() {
    return 1 + this.margin / 500;
  }

  private get hidden() {
    return this.plane.x < this.west + 30 || this.plane.x > this.east - 30;
  }

  constructor(
    private parts: Parts,
    private reduced: () => boolean,
    private landed: (yes: boolean) => void,
    private settled: () => void,
  ) {
    document.addEventListener("visibilitychange", this.wake);
    this.sizes.observe(parts.air);
    this.draw();
  }

  /** Écran tourné ou agrandi : l'avion garé dehors doit le rester. */
  private sizes = new ResizeObserver(() => {
    if (this.scene || (this.plane.x > -90 && this.plane.x < WIDTH + 90)) return;
    this.put(this.west, 130);
    this.draw();
  });

  destroy() {
    cancelAnimationFrame(this.frame);
    this.sizes.disconnect();
    document.removeEventListener("visibilitychange", this.wake);
  }

  // ---- Ce que l'application peut demander --------------------------------

  hover(over: boolean) {
    if (this.busy) return;
    this.play(over ? this.approach() : this.leave());
  }

  begin(direction: "send" | "receive", at?: Point) {
    this.busy = true;
    this.progressValue = 0;
    this.outcome = null;
    this.rate = 1;
    this.landed(false);
    this.play(direction === "send" ? this.send(at) : this.receive());
  }

  /** Retire le colis posé, sans l'ouvrir. */
  clear() {
    if (!this.busy) this.play(this.vanish());
  }

  /** Ouvre le colis posé. Rend le délai, en ms, avant que les fichiers en sortent. */
  unpack(done: () => void): number {
    if (this.reduced()) {
      this.clearParcel();
      this.draw();
      done();
      return 0;
    }
    this.play(this.opening(done));
    return POP_OUT * 1000;
  }

  progress(value: number) {
    this.progressValue = clamp(value, 0, 1);
  }

  /** `quick` : petit fichier, on raconte la même histoire en plus court. */
  finish(ok: boolean, quick: boolean) {
    this.outcome = ok ? "done" : "failed";
    if (ok) this.progressValue = 1;
    if (quick) this.rate = 1.9;
  }

  // ---- Scènes -------------------------------------------------------------

  private *approach(): Scene {
    this.clearParcel();
    this.landed(false);
    if (this.reduced()) return this.put(PICKUP, 190);
    if (this.hidden) this.put(this.west, 130);
    yield* this.fly({ x: PICKUP + 20, y: 190 }, 0.9 * this.far, out);
    const y = this.plane.y;
    for (let t = 0; ; ) {
      t += yield;
      this.plane.y = y + Math.sin(t * 2.4) * 5;
      this.plane.x = PICKUP + 20 + Math.sin(t * 1.1) * 7;
    }
  }

  private *vanish(): Scene {
    const { scale } = this.parcel;
    if (!this.reduced()) yield* this.tween(0.2, (t) => (this.parcel.scale = scale * (1 - into(t))));
    this.clearParcel();
    this.landed(false);
  }

  private *leave(): Scene {
    if (this.reduced()) return this.put(this.west, 130);
    if (this.plane.x < this.west + 30) return;
    yield* this.turn(-1, 0.35);
    yield* this.fly({ x: this.west, y: 120 }, 0.6 * this.far, into);
    this.plane.face = 1;
  }

  private *send(at: Point = { x: 200, y: 260 }): Scene {
    this.resetParcel(at);
    const pick = { x: PICKUP, y: GROUND };
    if (this.reduced()) {
      this.hang();
    } else {
      // Le fichier devient un colis, qui saute sur la colline.
      yield* this.tween(0.26, (t) => (this.parcel.scale = pop(t)));
      const from = { ...at };
      yield* this.tween(0.36, (t) => {
        this.parcel.x = mix(from.x, pick.x, soft(t));
        this.parcel.y = mix(from.y, pick.y, into(t)) - Math.sin(Math.PI * t) * 34;
        this.parcel.angle = Math.sin(Math.PI * t) * -8;
      });
      // L'avion descend le chercher.
      if (this.hidden) this.put(this.west, 200);
      const over = this.aboveParcel(pick);
      yield* this.together(this.fly(over, 0.55 * this.far, soft), this.bounce(5));
      this.hang();
    }
    const from = { x: PICKUP, y: 205 };
    const to = { x: 322, y: 150 };
    if (!this.reduced()) yield* this.fly(from, 0.5, soft);
    yield* this.follow(from, to);
    this.hideRoute();
    if (this.outcome === "done") {
      if (!this.reduced()) yield* this.fly({ x: this.east, y: 118 }, 0.8 * this.far, into);
      this.clearParcel();
      this.put(this.west, 130);
    } else {
      yield* this.bringBack();
    }
    this.end();
  }

  private *receive(): Scene {
    this.clearParcel();
    this.resetParcel({ x: this.west, y: 0 });
    this.parcel.scale = 1;
    const from = { x: 44, y: 128 };
    const to = { x: 200, y: 158 };
    this.put(this.west, 110);
    this.hang();
    if (!this.reduced()) yield* this.fly(from, 0.7 * this.far, out);
    yield* this.follow(from, to);
    this.hideRoute();
    if (this.outcome === "done") {
      yield* this.deliver();
      this.landed(true);
    } else if (!this.reduced()) {
      yield* this.turn(-1, 0.5);
      yield* this.fly({ x: this.west, y: 110 }, 0.7 * this.far, into);
      this.clearParcel();
      this.plane.face = 1;
    } else {
      this.clearParcel();
      this.put(this.west, 130);
    }
    this.end();
  }

  /** L'avion est exactement là où en est le transfert. */
  private *follow(from: Point, to: Point): Scene {
    this.routeFrom = from;
    this.routeTo = to;
    if (this.reduced()) {
      this.put(from.x, from.y);
      while (!this.outcome) {
        yield;
        this.put(mix(from.x, to.x, this.progressValue), mix(from.y, to.y, this.progressValue));
      }
      return;
    }
    let shown = 0;
    for (let t = 0; ; ) {
      const dt = yield;
      t += dt;
      shown += (this.progressValue - shown) * (1 - Math.exp(-dt * 7));
      const lift = Math.min(1, t * 1.5);
      this.plane.x = mix(from.x, to.x, shown);
      this.plane.y = mix(from.y, to.y, shown) + Math.sin(t * 2.1) * 4 * lift;
      this.plane.tilt += (Math.cos(t * 2.1) * 1.6 - 2 - this.plane.tilt) * Math.min(1, dt * 5);
      if (this.outcome === "failed" || (this.outcome === "done" && shown > 0.985)) return;
    }
  }

  /** Largage, parachute, atterrissage. */
  private *deliver(): Scene {
    const p = this.parcel;
    if (this.reduced()) {
      this.hung = false;
      Object.assign(p, { x: 200, y: GROUND, angle: 0, scale: 1 });
      return this.put(this.west, 130);
    }
    const start = this.parcelSpot();
    this.hung = false;
    Object.assign(p, { x: start.x, y: start.y, angle: start.angle });
    this.chute = { open: 0, alpha: 1, lean: 0 };
    const open = start.y + 34;
    const angle = start.angle;
    const fall = function* (this: Stage): Scene {
      yield* this.tween(0.3, (t) => {
        p.y = mix(start.y, open, into(t));
        p.angle = mix(angle, 0, t);
        this.chute.open = 0.25 * t;
      });
      const drop = GROUND - open;
      yield* this.tween(1.75, (t) => {
        this.chute.open = t < 0.2 ? mix(0.25, 1, pop(t / 0.2)) : 1;
        // Freiné quand la voile se gonfle, puis descente régulière.
        p.y = open + drop * (t < 0.12 ? t * 0.8 : 0.096 + (t - 0.12) * 1.0273);
        const calm = 1 - t;
        p.angle = Math.sin(t * 9) * 9 * calm;
        p.x = mix(start.x, 200, soft(t)) + Math.sin(t * 9 + 0.6) * 9 * calm;
      });
      Object.assign(p, { x: 200, y: GROUND, angle: 0 });
      yield* this.together(this.bounce(9), this.fold());
    }.bind(this)();
    yield* this.together(fall, this.fly({ x: this.east, y: 96 }, 1.1 * this.far, into));
    this.put(this.west, 130);
  }

  /** Les rabats s'ouvrent, les fichiers s'envolent, le carton s'efface. */
  private *opening(done: () => void): Scene {
    const { parcel, box } = this;
    yield* this.tween(UNPACK, (p) => {
      const t = p * UNPACK;
      // Le carton se tasse, puis s'étire quand tout jaillit.
      const press = part(t, 0, 0.16);
      const spring = part(t, 0.16, 0.7);
      parcel.squash = t < 0.16 ? soft(press) * 1.3 : Math.cos(spring * 11) * 1.3 * (1 - spring) ** 2;
      parcel.y = GROUND;
      box.open = pop(part(t, 0.16, 0.52));
      box.rise = part(t, 0.26, 0.92);
      box.spark = part(t, 0.24, 0.95);
      box.fade = into(part(t, 0.86, 1.2));
      const gone = part(t, 1.15, UNPACK);
      parcel.scale = 1 - into(gone) * 0.55;
      parcel.alpha = 1 - soft(gone);
      parcel.y = GROUND + into(gone) * 9;
    });
    this.clearParcel();
    done();
  }

  /** La voile retombe derrière le colis. */
  private *fold(): Scene {
    yield* this.tween(0.55, (t) => {
      this.chute.open = mix(1, 0.3, soft(t));
      this.chute.lean = soft(t) * 62;
      this.chute.alpha = 1 - into(t);
    });
    this.chute.open = 0;
  }

  private *bounce(height: number): Scene {
    yield* this.tween(0.5, (t) => {
      const hop = t < 0.62 ? Math.sin((t / 0.62) * Math.PI) : Math.sin(((t - 0.62) / 0.38) * Math.PI) * 0.28;
      this.parcel.y = GROUND - hop * height;
      this.parcel.squash = t < 0.14 ? 1 - t / 0.14 : 0;
    });
    this.parcel.y = GROUND;
    this.parcel.squash = 0;
  }

  /** Demi-tour, puis le colis est reposé d'où il venait. */
  private *bringBack(): Scene {
    if (this.reduced()) {
      this.clearParcel();
      return this.put(this.west, 130);
    }
    yield* this.turn(-1, 0.5);
    const distance = Math.abs(this.plane.x - PICKUP);
    yield* this.fly(this.aboveParcel({ x: PICKUP, y: GROUND }), 0.55 + distance / 420, soft);
    this.hung = false;
    Object.assign(this.parcel, { x: PICKUP, y: GROUND, angle: 0 });
    const gone = function* (this: Stage): Scene {
      yield* this.fly({ x: this.west, y: 170 }, 0.75 * this.far, into);
      this.plane.face = 1;
    }.bind(this)();
    yield* this.together(gone, this.bounce(4));
    yield* this.tween(0.4, (t) => (this.parcel.alpha = 1 - t));
    this.clearParcel();
  }

  // ---- Briques -------------------------------------------------------------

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

  private *fly(to: Point, seconds: number, ease: (t: number) => number): Scene {
    const p = this.plane;
    const from = { ...p };
    const slope = clamp(((to.y - from.y) / Math.max(60, Math.abs(to.x - from.x))) * 24, -16, 16);
    yield* this.tween(seconds, (t) => {
      p.x = mix(from.x, to.x, ease(t));
      p.y = mix(from.y, to.y, ease(t));
      p.tilt = mix(from.tilt, 0, t) + slope * Math.sin(Math.PI * t);
    });
  }

  private *turn(face: 1 | -1, seconds: number): Scene {
    const p = this.plane;
    if (p.face === face) return;
    const { x, y, tilt } = p;
    const way = -face;
    yield* this.tween(seconds, (t) => {
      p.face = mix(way, face, soft(t));
      p.x = x + Math.sin(Math.PI * t) * 16 * way;
      p.y = y - Math.sin(Math.PI * t) * 16;
      p.tilt = tilt * (1 - t);
    });
    p.face = face;
  }

  private aboveParcel(p: Point): Point {
    return { x: p.x, y: p.y - HALF - ROPE - 12 };
  }

  private put(x: number, y: number) {
    Object.assign(this.plane, { x, y, tilt: 0, face: 1 });
  }

  private hang() {
    this.hung = true;
    this.parcel.scale = 1;
    this.swing = { angle: 0, speed: 0, vx: 0, x: this.plane.x };
  }

  private resetParcel(at: Point) {
    this.hung = false;
    this.chute = { open: 0, alpha: 1, lean: 0 };
    this.box = { open: 0, rise: 0, fade: 0, spark: 0 };
    this.parcel = { x: at.x, y: at.y, angle: 0, scale: 0, squash: 0, alpha: 1 };
  }

  private clearParcel() {
    this.resetParcel({ x: 0, y: 0 });
  }

  private hideRoute() {
    this.routeFrom = null;
  }

  private end() {
    this.busy = false;
    this.rate = 1;
    this.settled();
  }

  private parcelSpot() {
    const a = (this.swing.angle * Math.PI) / 180;
    const length = ROPE + HALF;
    return {
      x: this.plane.x - Math.sin(a) * length,
      y: this.plane.y + 12 + Math.cos(a) * length,
      angle: this.swing.angle,
    };
  }

  // ---- Boucle ----------------------------------------------------------------

  private play(scene: Scene) {
    this.hideRoute();
    this.scene = scene;
    if (scene.next().done && this.scene === scene) this.scene = null;
    this.draw();
    this.wake();
  }

  /** Aucune image n'est calculée sans scène en cours, ni fenêtre cachée. */
  private wake = () => {
    cancelAnimationFrame(this.frame);
    if (!this.scene || document.hidden) return;
    this.last = performance.now();
    this.frame = requestAnimationFrame(this.step);
  };

  private step = (now: number) => {
    const dt = clamp((now - this.last) / 1000, 0, 0.1) * this.rate;
    this.last = now;
    this.clock += dt;
    const scene = this.scene;
    if (scene && scene.next(dt).done && this.scene === scene) this.scene = null;
    this.sway(dt);
    this.draw();
    if (this.scene) this.frame = requestAnimationFrame(this.step);
  };

  /** Le colis se balance sous l'avion, comme un pendule. */
  private sway(dt: number) {
    if (dt <= 0) return;
    const s = this.swing;
    const vx = (this.plane.x - s.x) / dt;
    const pull = clamp((vx - s.vx) / dt, -900, 900);
    s.speed += (pull * 0.5 - 42 * s.angle - 3.4 * s.speed) * dt;
    s.angle = clamp(s.angle + s.speed * dt, -32, 32);
    s.vx = vx;
    s.x = this.plane.x;
  }

  private draw() {
    const { plane, parcel, chute, parts } = this;
    const spot = this.hung ? this.parcelSpot() : parcel;
    if (this.hung) Object.assign(parcel, spot);

    parts.plane.setAttribute("transform", `translate(${plane.x} ${plane.y})`);
    parts.body.setAttribute("transform", `scale(${plane.face} 1) rotate(${plane.tilt})`);

    const s = Math.max(0, parcel.scale);
    const sq = parcel.squash * 0.12;
    parts.parcel.style.opacity = s > 0 ? String(parcel.alpha) : "0";
    parts.parcel.setAttribute(
      "transform",
      `translate(${spot.x} ${spot.y + HALF * sq}) rotate(${spot.angle}) scale(${s * (1 + sq)} ${s * (1 - sq)})`,
    );

    parts.rope.style.opacity = this.hung ? "1" : "0";
    if (this.hung) {
      const a = (spot.angle * Math.PI) / 180;
      parts.rope.setAttribute("x1", String(plane.x));
      parts.rope.setAttribute("y1", String(plane.y + 12));
      parts.rope.setAttribute("x2", String(spot.x + Math.sin(a) * HALF));
      parts.rope.setAttribute("y2", String(spot.y - Math.cos(a) * HALF));
    }

    const o = Math.max(0, chute.open);
    parts.chute.style.opacity = o > 0 ? String(chute.alpha) : "0";
    parts.chute.setAttribute(
      "transform",
      `translate(0 -18) rotate(${chute.lean}) scale(${Math.min(1.08, 0.35 + o * 0.65)} ${o}) translate(0 18)`,
    );

    this.drawBox();

    const from = this.routeFrom;
    parts.route.style.opacity = from ? "0.35" : "0";
    parts.trail.style.opacity = from ? "0.95" : "0";
    if (from) {
      parts.route.setAttribute("d", `M${from.x} ${from.y}L${this.routeTo.x} ${this.routeTo.y}`);
      const t = clamp((plane.x - from.x) / (this.routeTo.x - from.x), 0, 1);
      parts.trail.setAttribute("d", `M${from.x} ${from.y}L${mix(from.x, this.routeTo.x, t)} ${mix(from.y, this.routeTo.y, t)}`);
    }
  }

  private drawBox() {
    const { box, parts } = this;
    const open = box.open > 0;
    parts.inside.style.opacity = parts.flaps.style.opacity = open ? "1" : "0";
    parts.sheets.style.opacity = open ? String(1 - box.fade) : "0";
    parts.sparks.style.opacity = open && box.spark < 1 ? "1" : "0";
    if (!open) return;

    const [left, right] = parts.flaps.children;
    left.setAttribute("transform", `translate(-21 -17) rotate(${-208 * box.open})`);
    right.setAttribute("transform", `translate(21 -17) scale(-1 1) rotate(${-208 * box.open})`);

    const sheets = [...parts.sheets.children];
    const middle = (sheets.length - 1) / 2;
    sheets.forEach((sheet, i) => {
      const side = i - middle;
      // Celui du milieu part en premier et monte le plus haut.
      const r = part(box.rise, Math.abs(side) * 0.14, 1);
      const y = -2 - out(r) * (76 - Math.abs(side) * 12) - box.fade * 26;
      const turn = side * 15 * out(r) + Math.sin(r * 7) * 7 * (1 - r);
      sheet.setAttribute("transform", `translate(${side * 31 * out(r)} ${y}) rotate(${turn}) scale(${mix(0.72, 1, out(r))})`);
    });

    const dots = [...parts.sparks.children];
    dots.forEach((dot, i) => {
      const a = mix(-168, -12, i / (dots.length - 1)) * (Math.PI / 180);
      const far = out(box.spark) * (i % 2 ? 62 : 48);
      dot.setAttribute("transform", `translate(${Math.cos(a) * far} ${-18 + Math.sin(a) * far + into(box.spark) * 16}) scale(${1 - into(box.spark)})`);
    });
  }
}
