// 部材の3D表示。箱を1回の命令で、円の断面の部材があれば円柱をもう1回でまとめて描き、動いている間だけ描き直す。
import type { Analysis, Bar, GridLine, Vec3 } from './types';

export const LAYERS = [
  { name: '柱', color: '#d9a765' },
  { name: '横架材', color: '#b9793f' },
  { name: '面材', color: '#8fb3a5' },
  { name: '筋かい・斜材', color: '#3f78b5' },
  { name: '通り芯', color: '#8a8d88' },
  { name: '外壁', color: '#c9a58c' },
  { name: '屋根', color: '#7d8fb0' },
  { name: '屋外床', color: '#8fae7a' },
  { name: '内壁', color: '#6fb0b8' },
  { name: '間仕切壁', color: '#9c8fc0' },
  { name: '小屋裏', color: '#c9a227' },
] as const;
const LAYER_OF = { column: 0, beam: 1, diagonal: 3, panel: 2, brace: 3, device: 3, slab: 2 } as const;
const GRID = 4;
export const PANEL = { 外壁: 5, 屋根: 6, 屋外床: 7, 内壁: 8, 間仕切壁: 9, 小屋裏: 10 } as const;
/** 表と裏のある面の、裏の色 */
export const BACK = '#c4547a';
const N = 18; // 部材1つの数値の数: 中心3、半分の寸法3、材軸3、せいの向き3、種類1、円の断面なら1、両端の切り口の傾き4
const SIDES = 32; // 円柱の側面の数

const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 =>
  [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const mix = (a: Vec3, b: Vec3, k: number): Vec3 => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];
const norm = (a: Vec3): Vec3 => mix([0, 0, 0], a, 1 / Math.hypot(...a));
const hex = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);

const VERTEX = `#version 300 es
layout(location=0)in vec3 p;layout(location=1)in vec3 n;
layout(location=2)in vec3 c;layout(location=3)in vec3 h;layout(location=4)in vec3 ax;layout(location=5)in vec3 az;layout(location=6)in float k;layout(location=7)in float r;layout(location=8)in vec4 q;
uniform mat4 V;uniform float R;uniform vec3 eye;uniform vec2 S;uniform vec3 K[${LAYERS.length}];uniform float hid[${LAYERS.length}];
out vec3 vl;out float vd;flat out vec3 vh,vc;flat out float vs;out vec3 vn;
void main(){vec3 ay=cross(az,ax);mat3 B=mat3(ax,ay,az);vec3 w=c+B*(p*h)+ax*p.x*dot(p.x>0.?q.zw:q.xy,p.yz*h.yz);int i=int(k+.5);
 vl=p*h;vh=h;vn=B*n;vd=distance(eye,w);float id=float(gl_InstanceID);vs=id>=S.x&&id<S.y?1.:0.;vc=K[i];
 gl_Position=hid[i]>.5||r!=R?vec4(2,2,2,1):V*vec4(w,1);}`;
const FRAGMENT = `#version 300 es
precision highp float;in vec3 vl,vn;in float vd;flat in vec3 vh,vc;flat in float vs;uniform float px,R;out vec4 o;
void main(){float l=.62+.3*max(dot(normalize(vn),normalize(vec3(.45,-.7,.9))),0.)+.12*max(vn.z,0.);
 vec3 d=vh-abs(vl);float e=R>.5?max(d.x,vh.y-length(vl.yz)):max(min(d.x,d.y),min(max(d.x,d.y),d.z)),w=px*vd,t=min(vh.y,vh.z);
 float line=(1.-smoothstep(.5*w,1.5*w,e))*clamp(t/w/3.,0.,1.)*.55;
 vec3 col=mix(vc,vec3(.85,.2,.1),vs*.8)*l;o=vec4(mix(col,vec3(.08),line),1);}`;

// 外壁、屋根、屋外床、内壁、間仕切壁、小屋裏の面。中の部材が見えるように透かして塗り、輪郭は透かさずに描く
const PANEL_VERTEX = `#version 300 es
layout(location=0)in vec3 p;uniform mat4 V;void main(){gl_Position=V*vec4(p,1);}`;
const PANEL_FRAGMENT = `#version 300 es
precision mediump float;uniform vec4 C;out vec4 o;void main(){o=C;}`;

export type WheelDevice = 'auto' | 'pad' | 'mouse';
interface Camera { y: number; p: number; d: number; t: Vec3 }

export class Viewer {
  /** 部材を選んだとき(何もない所では null) */
  onSelect: (bar: Bar | null) => void = () => {};
  wheelDevice: WheelDevice = 'auto';

  private gl: WebGL2RenderingContext;
  private u: Record<string, WebGLUniformLocation | null> = {};
  private buffer: WebGLBuffer;
  private data = new Float32Array();
  private count = 0;
  private program!: WebGLProgram;
  /** 箱と円柱。どちらも同じ部材の数値を読み、形の合わない部材を描かない */
  private meshes: { array: WebGLVertexArrayObject; vertices: number }[] = [];
  private hasRound = false;
  private panel!: { program: WebGLProgram; array: WebGLVertexArrayObject; buffer: WebGLBuffer; V: WebGLUniformLocation | null; C: WebGLUniformLocation | null };
  private panelData = new Float32Array();
  /** 面の種類ごとの、三角形と輪郭の頂点の範囲 */
  private parts: { layer: number; sides: boolean; fill: [number, number]; line: [number, number] }[] = [];
  private bars: Bar[] = [];
  private hidden = new Set<number>();
  private selected: Bar | null = null;
  private labels: { el: HTMLElement; at: Vec3 }[] = [];
  private box = { c: [0, 0, 0] as Vec3, r: 5 };
  private cam: Camera = { y: -0.95, p: 0.42, d: 20, t: [0, 0, 0] };
  private W = 1;
  private H = 1;
  private bg = [1, 1, 1];
  private need = false;
  private running = false;
  private fly: { a: Camera; b: Camera; t0?: number } | null = null;
  private glide: { v: [number, number]; f: (x: number, y: number) => void; t: number } | null = null;

  constructor(private canvas: HTMLCanvasElement, private overlay: HTMLElement) {
    const gl = canvas.getContext('webgl2', { antialias: true, powerPreference: 'high-performance' });
    if (!gl) throw new Error('この環境では3D表示(WebGL2)を使えません');
    this.gl = gl;
    this.buffer = gl.createBuffer();
    this.setup();
    canvas.addEventListener('webglcontextlost', (e) => e.preventDefault());
    canvas.addEventListener('webglcontextrestored', () => { this.setup(); this.upload(); });
    this.listen();
    const theme = () => {
      const x = document.createElement('canvas').getContext('2d', { willReadFrequently: true })!;
      x.fillStyle = getComputedStyle(canvas).backgroundColor;
      x.fillRect(0, 0, 1, 1);
      this.bg = [...x.getImageData(0, 0, 1, 1).data].slice(0, 3).map((v) => v / 255);
      this.draw();
    };
    theme();
    matchMedia('(prefers-color-scheme:dark)').addEventListener('change', theme);
    new MutationObserver(theme).observe(document.documentElement, { attributes: true });
    new ResizeObserver(() => this.resize()).observe(canvas);
  }

  /** 建物を表示する。最初の1回だけ全体が入る位置に合わせ、編集中は視点を動かさない。 */
  show(a: Analysis) {
    if (!a.building) return;
    const first = this.count === 0;
    this.bars = a.bars;
    const out: number[] = [];
    const push = (s: Vec3, e: Vec3, width: number, depth: number, up: Vec3, layer: number, round = false, slopes = [0, 0, 0, 0]) => {
      const v = mix(e, s, -1), len = Math.hypot(...v);
      out.push(...mix(mix(s, e, 1), [0, 0, 0], 0).map((x) => x / 2000), len / 2000, width / 2000, depth / 2000, ...norm(v), ...up, layer, Number(round), ...slopes);
    };
    // 斜めに切った端は、いちばん短くなる面だけを描く。ほかの面で切れる所は、取り付く材の中に隠れる
    const slope = (cuts: Bar['cuts'][0]) => cuts.find((c) => c.offset === 0)?.slope ?? [0, 0];
    for (const b of a.bars) push(b.start, b.end, b.width, b.depth, b.up, LAYER_OF[b.kind], b.section?.shape === 'circle', b.cuts.flatMap(slope));
    this.hasRound = a.bars.some((b) => b.section?.shape === 'circle');
    const { grid_x: gx, grid_y: gy } = a.building;
    const ends = (g: GridLine[]) => [g[0]!.position - 1000, g[g.length - 1]!.position + 1000] as const;
    const [x0, x1] = ends(gx), [y0, y1] = ends(gy);
    this.overlay.replaceChildren();
    this.labels = [];
    const label = (text: string, at: Vec3) => {
      const el = document.createElement('span');
      el.textContent = text;
      this.overlay.append(el);
      this.labels.push({ el, at });
    };
    for (const g of gx) { push([g.position, y0, 0], [g.position, y1, 0], 12, 4, [0, 0, 1], GRID); label(g.label, [g.position / 1000, y0 / 1000 - 0.25, 0]); }
    for (const g of gy) { push([x0, g.position, 0], [x1, g.position, 0], 12, 4, [0, 0, 1], GRID); label(g.label, [x0 / 1000 - 0.25, g.position / 1000, 0]); }
    this.data = new Float32Array(out);
    this.count = out.length / N;
    const lo: Vec3 = [Infinity, Infinity, 0], hi: Vec3 = [-Infinity, -Infinity, 0];
    for (let i = 0; i < this.count; i++) for (let k = 0; k < 3; k++) {
      const v = this.data[i * N + k]!;
      lo[k] = Math.min(lo[k]!, v); hi[k] = Math.max(hi[k]!, v);
    }
    for (const p of a.panels) for (const c of p.corners) for (let k = 0; k < 3; k++) {
      lo[k] = Math.min(lo[k]!, c[k]! / 1000); hi[k] = Math.max(hi[k]!, c[k]! / 1000);
    }
    this.box = { c: mix(mix(lo, hi, 1), [0, 0, 0], 0).map((v) => v / 2) as Vec3, r: Math.hypot(...mix(hi, lo, -1)) / 2 + 1.5 };
    this.parts = [];
    const points: Vec3[] = [];
    for (const [role, layer] of Object.entries(PANEL)) {
      const faces = a.panels.filter((p) => p.role === role), start = points.length;
      for (const f of faces) for (const t of f.triangles) points.push(...t.map((i) => f.corners[i]!));
      const middle = points.length;
      for (const f of faces) f.corners.forEach((c, i) => points.push(c, f.corners[(i + 1) % f.corners.length]!));
      this.parts.push({ layer, sides: faces.some((p) => p.has_sides), fill: [start, middle - start], line: [middle, points.length - middle] });
    }
    this.panelData = new Float32Array(points.flat().map((v) => v / 1000));
    const s = this.selected;
    if (s) this.selected = a.bars.find((b) => b.item === s.item) ?? null;
    this.upload();
    if (first) this.cam = this.home();
    this.draw();
  }

  select(bar: Bar | null) { this.selected = bar; this.draw(); }
  toggle(layer: number, visible: boolean) { if (visible) this.hidden.delete(layer); else this.hidden.add(layer); this.draw(); }

  /** 決まった向きから見る */
  view(name: 'all' | 'top' | 'front' | 'side') {
    const b = this.home();
    if (name === 'top') [b.y, b.p] = [-Math.PI / 2, 1.5707];
    if (name === 'front') [b.y, b.p] = [-Math.PI / 2, 0];
    if (name === 'side') [b.y, b.p] = [0, 0];
    this.flyTo(b);
  }

  /** テスト用: 部材の画面上の位置 */
  locate(bar: Bar): [number, number] {
    const p = this.project(mix(mix(bar.start, bar.end, 1), [0, 0, 0], 0).map((v) => v / 2000) as Vec3);
    return [p[0], p[1]];
  }

  private setup() {
    const gl = this.gl;
    const shader = (type: number, text: string) => {
      const s = gl.createShader(type)!;
      gl.shaderSource(s, text);
      gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS) && !gl.isContextLost()) throw new Error(gl.getShaderInfoLog(s) ?? '');
      return s;
    };
    const link = (vertex: string, fragment: string) => {
      const p = gl.createProgram();
      gl.attachShader(p, shader(gl.VERTEX_SHADER, vertex));
      gl.attachShader(p, shader(gl.FRAGMENT_SHADER, fragment));
      gl.linkProgram(p);
      return p;
    };
    const second = link(PANEL_VERTEX, PANEL_FRAGMENT), array = gl.createVertexArray(), points = gl.createBuffer();
    gl.bindVertexArray(array);
    gl.bindBuffer(gl.ARRAY_BUFFER, points);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
    this.panel = { program: second, array, buffer: points, V: gl.getUniformLocation(second, 'V'), C: gl.getUniformLocation(second, 'C') };
    // 画面の不透明度は 1 のままにして、背景のページが透けないようにする
    gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    const program = this.program = link(VERTEX, FRAGMENT);
    gl.useProgram(program);
    for (const n of ['V', 'eye', 'S', 'K', 'hid', 'px', 'R']) this.u[n] = gl.getUniformLocation(program, n);
    const cube: number[] = [];
    for (let a = 0; a < 3; a++) for (const s of [-1, 1]) {
      const n = [0, 0, 0]; n[a] = s;
      const corner = (i: number, j: number) => { const v = [0, 0, 0]; v[a] = s; v[(a + 1) % 3] = i; v[(a + 2) % 3] = j; cube.push(...v, ...n); };
      const f = s > 0 ? [[-1, -1], [1, -1], [1, 1], [-1, -1], [1, 1], [-1, 1]] : [[-1, -1], [1, 1], [1, -1], [-1, -1], [-1, 1], [1, 1]];
      for (const [i, j] of f) corner(i!, j!);
    }
    // 材軸が x の、半径1の円柱。側面の法線は円に合わせ、丸く見せる
    const cylinder: number[] = [];
    for (let i = 0; i < SIDES; i++) {
      const [a, b] = [i, i + 1].map((k) => [Math.cos((2 * Math.PI * k) / SIDES), Math.sin((2 * Math.PI * k) / SIDES)] as const) as [readonly [number, number], readonly [number, number]];
      for (const [x, p] of [[-1, a], [1, b], [1, a], [-1, a], [-1, b], [1, b]] as const) cylinder.push(x, ...p, 0, ...p);
      cylinder.push(1, 0, 0, 1, 0, 0, 1, ...a, 1, 0, 0, 1, ...b, 1, 0, 0);
      cylinder.push(-1, 0, 0, -1, 0, 0, -1, ...b, -1, 0, 0, -1, ...a, -1, 0, 0);
    }
    this.buffer = gl.createBuffer();
    this.meshes = [cube, cylinder].map((mesh) => {
      const array = gl.createVertexArray();
      gl.bindVertexArray(array);
      gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(mesh), gl.STATIC_DRAW);
      for (const l of [0, 1]) { gl.enableVertexAttribArray(l); gl.vertexAttribPointer(l, 3, gl.FLOAT, false, 24, l * 12); }
      gl.bindBuffer(gl.ARRAY_BUFFER, this.buffer);
      for (const [l, n, o] of [[2, 3, 0], [3, 3, 3], [4, 3, 6], [5, 3, 9], [6, 1, 12], [7, 1, 13], [8, 4, 14]] as const) {
        gl.enableVertexAttribArray(l);
        gl.vertexAttribPointer(l, n, gl.FLOAT, false, N * 4, o * 4);
        gl.vertexAttribDivisor(l, 1);
      }
      return { array, vertices: mesh.length / 6 };
    });
    gl.uniform3fv(this.u.K!, LAYERS.flatMap((l) => hex(l.color)));
    gl.enable(gl.DEPTH_TEST);
    gl.enable(gl.CULL_FACE);
  }

  private upload() {
    this.gl.bindBuffer(this.gl.ARRAY_BUFFER, this.buffer);
    this.gl.bufferData(this.gl.ARRAY_BUFFER, this.data, this.gl.DYNAMIC_DRAW);
    this.gl.bindBuffer(this.gl.ARRAY_BUFFER, this.panel.buffer);
    this.gl.bufferData(this.gl.ARRAY_BUFFER, this.panelData, this.gl.DYNAMIC_DRAW);
    this.draw();
  }

  private resize() {
    const r = Math.min(devicePixelRatio || 1, 3), b = this.canvas.getBoundingClientRect();
    if (!b.width || !b.height) return;
    const first = this.W < 2;
    this.W = this.canvas.width = Math.round(b.width * r);
    this.H = this.canvas.height = Math.round(b.height * r);
    if (first) this.cam = this.home();
    this.draw();
  }

  private readonly T = Math.tan(0.36);
  private home(): Camera {
    return { y: -0.95, p: 0.42, d: this.box.r * (this.W < this.H ? 2.7 * Math.min(1.3, (this.H / this.W) * 0.75) : 2.5), t: [...this.box.c] };
  }
  private axes() {
    const { y, p } = this.cam, c = Math.cos(p);
    const d: Vec3 = [c * Math.cos(y), c * Math.sin(y), Math.sin(p)], r: Vec3 = [-Math.sin(y), Math.cos(y), 0], q = cross(d, r);
    return { d, r, q, e: mix(this.cam.t, d, this.cam.d) };
  }
  private project(p: Vec3): Vec3 {
    const { d, r, q, e } = this.axes(), v = mix(p, e, -1), z = -dot(d, v), w = this.canvas.clientWidth, h = this.canvas.clientHeight;
    return [w / 2 + (dot(r, v) / z / this.T) * (h / 2), h / 2 - (dot(q, v) / z / this.T) * (h / 2), z];
  }

  draw() {
    this.need = true;
    if (!this.running) { this.running = true; requestAnimationFrame((t) => this.tick(t)); }
  }

  private tick(t: number) {
    const f = this.fly, g = this.glide;
    if (f) {
      const s = Math.min(1, (t - (f.t0 ??= t)) / 260), k = s * s * (3 - 2 * s);
      this.cam = { y: f.a.y + (f.b.y - f.a.y) * k, p: f.a.p + (f.b.p - f.a.p) * k, d: f.a.d + (f.b.d - f.a.d) * k, t: mix(f.a.t, mix(f.b.t, f.a.t, -1), k) };
      this.need = true;
      if (s === 1) this.fly = null;
    }
    if (g) {
      const dt = Math.min(40, g.t ? t - g.t : 16);
      g.t = t;
      g.f(g.v[0] * dt, g.v[1] * dt);
      const k = Math.exp(-dt / 325);
      g.v = [g.v[0] * k, g.v[1] * k];
      this.need = true;
      if (Math.hypot(...g.v) < 0.012) this.glide = null;
    }
    if (!this.need) { this.running = false; return; }
    this.need = false;
    this.paint();
    requestAnimationFrame((n) => this.tick(n));
  }

  private paint() {
    const gl = this.gl, { d, r, q, e } = this.axes(), as = this.W / this.H;
    const far = dot(d, mix(e, this.box.c, -1)) + this.box.r, n = Math.max(0.05, far - 2 * this.box.r, far / 4000);
    const f = 1 / this.T, A = (far + n) / (n - far), B = (2 * far * n) / (n - far), m = new Float32Array(16);
    for (let i = 0; i < 3; i++) { m[i * 4] = (r[i]! * f) / as; m[i * 4 + 1] = q[i]! * f; m[i * 4 + 2] = d[i]! * A; m[i * 4 + 3] = -d[i]!; }
    m[12] = (-dot(r, e) * f) / as; m[13] = -dot(q, e) * f; m[14] = -dot(d, e) * A + B; m[15] = dot(d, e);
    gl.viewport(0, 0, this.W, this.H);
    gl.clearColor(this.bg[0]!, this.bg[1]!, this.bg[2]!, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.useProgram(this.program);
    gl.uniformMatrix4fv(this.u.V!, false, m);
    gl.uniform3fv(this.u.eye!, e);
    gl.uniform1f(this.u.px!, (2 * this.T) / this.H);
    // 同じ部材の箱(たすき掛けの2本など)は続けて並ぶ
    const s = this.selected, same = (b: Bar) => s !== null && b.item === s.item;
    const from = this.bars.findIndex(same);
    gl.uniform2f(this.u.S!, from, from < 0 ? -1 : from + this.bars.filter(same).length);
    gl.uniform1fv(this.u.hid!, LAYERS.map((_, k) => (this.hidden.has(k) ? 1 : 0)));
    this.meshes.slice(0, this.hasRound ? 2 : 1).forEach(({ array, vertices }, round) => {
      gl.bindVertexArray(array);
      gl.uniform1f(this.u.R!, round);
      gl.drawArraysInstanced(gl.TRIANGLES, 0, vertices, this.count);
    });
    this.paintPanels(m);
    const grid = !this.hidden.has(GRID);
    for (const l of this.labels) {
      const [x, y, z] = this.project(l.at);
      l.el.hidden = !grid || z < 0.1;
      l.el.style.transform = `translate(${x.toFixed(1)}px,${y.toFixed(1)}px) translate(-50%,-50%)`;
    }
  }

  private paintPanels(m: Float32Array) {
    const gl = this.gl, { program, array, V, C } = this.panel;
    gl.useProgram(program);
    gl.bindVertexArray(array);
    gl.uniformMatrix4fv(V, false, m);
    gl.enable(gl.BLEND);
    // 奥の面も透けて見えるように、奥行きは比べるだけで書き込まない
    gl.depthMask(false);
    for (const p of this.parts.filter((p) => !this.hidden.has(p.layer))) {
      const [r, g, b] = hex(LAYERS[p.layer]!.color) as Vec3;
      gl.uniform4f(C, r, g, b, 0.4);
      if (p.sides) {
        // 表から見える側と、裏から見える側を、違う色で塗る
        gl.enable(gl.CULL_FACE);
        gl.drawArrays(gl.TRIANGLES, ...p.fill);
        gl.cullFace(gl.FRONT);
        gl.uniform4f(C, ...hex(BACK) as Vec3, 0.28);
        gl.drawArrays(gl.TRIANGLES, ...p.fill);
        gl.cullFace(gl.BACK);
      } else {
        gl.disable(gl.CULL_FACE);
        gl.drawArrays(gl.TRIANGLES, ...p.fill);
      }
      gl.uniform4f(C, r * 0.6, g * 0.6, b * 0.6, 1);
      gl.drawArrays(gl.LINES, ...p.line);
    }
    gl.depthMask(true);
    gl.enable(gl.CULL_FACE);
    gl.disable(gl.BLEND);
  }

  // ---- 操作 ----
  private flyTo(b: Camera) {
    const turns = Math.round((this.cam.y - b.y) / (2 * Math.PI));
    this.glide = null;
    this.fly = { a: { ...this.cam, y: this.cam.y - turns * 2 * Math.PI }, b };
    this.draw();
  }
  private at(e: { clientX: number; clientY: number }): [number, number] {
    const b = this.canvas.getBoundingClientRect();
    return [((e.clientX - b.left) / b.width) * 2 - 1, 1 - ((e.clientY - b.top) / b.height) * 2];
  }
  private pan = (dx: number, dy: number) => {
    const { r, q } = this.axes(), k = (2 * this.T * this.cam.d) / this.canvas.clientHeight;
    this.cam.t = mix(mix(this.cam.t, r, -dx * k), q, dy * k);
  };
  private zoom(f: number, [nx, ny]: [number, number]) {
    const { r, q } = this.axes(), d0 = this.cam.d, d1 = Math.min(1500, Math.max(0.8, d0 * f)), k = (d0 - d1) * this.T;
    this.cam.d = d1;
    this.cam.t = mix(mix(this.cam.t, r, ((nx * this.W) / this.H) * k), q, ny * k);
  }
  /** 画面の中心(見ている点)を軸に回す。押した位置では軸を変えない */
  private turn = (dx: number, dy: number) => {
    this.cam.y -= dx * 0.006;
    this.cam.p = Math.min(1.5707, Math.max(-0.3, this.cam.p + dy * 0.006));
  };

  private pick([nx, ny]: [number, number]): Bar | null {
    const { d, r, q, e } = this.axes(), v = mix(mix(mix([0, 0, 0], d, -1), r, (nx * this.T * this.W) / this.H), q, ny * this.T);
    let best = Infinity, hit: Bar | null = null;
    this.bars.forEach((bar, i) => {
      const o = i * N, D = this.data;
      if (this.hidden.has(D[o + 12]!)) return;
      const c = mix([D[o]!, D[o + 1]!, D[o + 2]!], e, -1), X: Vec3 = [D[o + 6]!, D[o + 7]!, D[o + 8]!], Z: Vec3 = [D[o + 9]!, D[o + 10]!, D[o + 11]!];
      let lo = 0, hi = best;
      const axes = [X, cross(Z, X), Z];
      if (D[o + 13]) {
        // 材軸に直交する面の中で、円の中にある範囲。材軸に沿って見ても割れるように、a を 0 にしない
        const [, s, t] = axes.map((axis) => dot(axis, c)) as Vec3, [, g, h] = axes.map((axis) => dot(axis, v)) as Vec3;
        const a = Math.max(g * g + h * h, 1e-12), b = s * g + t * h, q = s * s + t * t - D[o + 4]! ** 2, root = b * b - a * q;
        if (root < 0) return;
        lo = Math.max(lo, (b - Math.sqrt(root)) / a);
        hi = Math.min(hi, (b + Math.sqrt(root)) / a);
      }
      (D[o + 13] ? axes.slice(0, 1) : axes).forEach((axis, k) => {
        const s = dot(axis, c), g = dot(axis, v), h = D[o + 3 + k]!;
        // 面に平行(g が 0)なら、間にあれば ±∞、外にあれば同じ符号の ∞ になる
        const a = (s - h) / g, b = (s + h) / g;
        lo = Math.max(lo, Math.min(a, b)); hi = Math.min(hi, Math.max(a, b));
      });
      if (lo <= hi && lo < best) { best = lo; hit = bar; }
    });
    return hit;
  }

  private listen() {
    const cv = this.canvas, touches = new Map<number, { x: number; y: number; button: number }>();
    const calm = matchMedia('(prefers-reduced-motion:reduce)');
    let moved = 0, vel: [number, number] = [0, 0], vt = 0, wasTwo = false, tapT = 0, tapP = [0, 0];
    const speed = (dx: number, dy: number, t: number) => {
      const dt = Math.max(1, t - vt), k = Math.min(1, dt / 40);
      vt = t;
      vel = [vel[0] * (1 - k) + (dx / dt) * k, vel[1] * (1 - k) + (dy / dt) * k];
    };
    const stop = () => { this.glide = null; this.fly = null; };
    cv.addEventListener('pointerdown', (e) => {
      try { cv.setPointerCapture(e.pointerId); } catch { /* 合成したイベントでは捕まえられない */ }
      const gliding = this.glide;
      stop();
      touches.set(e.pointerId, { x: e.clientX, y: e.clientY, button: e.button });
      vel = [0, 0]; vt = e.timeStamp;
      if (touches.size === 1) { moved = gliding ? 99 : 0; wasTwo = false; } else { moved = 99; wasTwo = true; }
    });
    cv.addEventListener('pointermove', (e) => {
      const o = touches.get(e.pointerId);
      if (!o) return;
      const dx = e.clientX - o.x, dy = e.clientY - o.y;
      if (touches.size === 1) {
        moved += Math.abs(dx) + Math.abs(dy);
        // 2本指で操作したあと、残りの1本で回転させない
        if (!wasTwo) {
          if (o.button || e.shiftKey) this.pan(dx, dy);
          else if (moved > 4) { this.turn(dx, dy); speed(dx, dy, e.timeStamp); }
        }
      } else if (touches.size === 2) {
        const g = [...touches].find(([i]) => i !== e.pointerId)![1];
        const a = Math.hypot(o.x - g.x, o.y - g.y), b = Math.hypot(e.clientX - g.x, e.clientY - g.y);
        this.pan(dx / 2, dy / 2);
        speed(dx / 2, dy / 2, e.timeStamp);
        if (a > 8 && b > 8) this.zoom(a / b, this.at({ clientX: (e.clientX + g.x) / 2, clientY: (e.clientY + g.y) / 2 }));
      }
      o.x = e.clientX; o.y = e.clientY;
      this.draw();
    });
    const up = (e: PointerEvent) => {
      const o = touches.get(e.pointerId);
      if (!o) return;
      const two = touches.size === 2;
      touches.delete(e.pointerId);
      if (e.type !== 'pointerup') return;
      if (!touches.size && moved <= 6 && !o.button) {
        const bar = this.pick(this.at(e));
        if (e.timeStamp - tapT < 320 && Math.hypot(e.clientX - tapP[0]!, e.clientY - tapP[1]!) < 30) { tapT = 0; this.focus(bar); }
        else { tapT = e.timeStamp; tapP = [e.clientX, e.clientY]; }
        this.select(bar);
        this.onSelect(bar);
        return;
      }
      if (e.pointerType === 'touch' && !calm.matches && e.timeStamp - vt < 60 && Math.hypot(...vel) > 0.08 && (two || (!touches.size && !wasTwo))) {
        this.glide = { v: vel, f: two ? this.pan : this.turn, t: 0 };
        this.draw();
      }
    };
    cv.addEventListener('pointerup', up);
    cv.addEventListener('pointercancel', up);
    cv.addEventListener('contextmenu', (e) => e.preventDefault());

    // ホイール: トラックパッドは2本指で移動・ピンチで拡大、マウスは回すと拡大
    const mac = /Mac/.test(navigator.platform);
    let seen: WheelDevice | null = null, wheelT = 0;
    const guess = (e: WheelEvent): WheelDevice => {
      if (seen && e.timeStamp - wheelT < 250) return seen; // 一続きの操作の途中では変えない
      if (e.deltaMode) return 'mouse';
      const legacy = Math.abs((e as WheelEvent & { wheelDeltaY?: number }).wheelDeltaY ?? 0);
      if (e.deltaX && e.deltaY) return 'pad';
      if (legacy && legacy % 120 === 0 && Math.abs(e.deltaY) >= 4 && legacy !== Math.abs(e.deltaY) * 3) return 'mouse';
      return mac || e.deltaX || Math.abs(e.deltaY) < 40 ? 'pad' : 'mouse';
    };
    const limit = (v: number, m: number) => Math.max(-m, Math.min(m, v));
    cv.addEventListener('wheel', (e) => {
      e.preventDefault();
      stop();
      const k = e.deltaMode === 1 ? 18 : e.deltaMode === 2 ? 300 : 1;
      if (e.ctrlKey) { this.zoom(Math.exp(limit(e.deltaY * k, 40) * 0.012), this.at(e)); this.draw(); return; }
      const g = this.wheelDevice === 'auto' ? guess(e) : this.wheelDevice;
      wheelT = e.timeStamp; seen = g;
      if (g === 'pad' && e.altKey) this.turn(-e.deltaX, -e.deltaY);
      else if (g === 'pad') this.pan(-e.deltaX * k, -e.deltaY * k);
      else this.zoom(Math.exp(limit((e.deltaY || e.deltaX) * k, 120) * 0.0022), this.at(e));
      this.draw();
    }, { passive: false });
    // Safari と macOS のアプリ内表示では、トラックパッドのピンチと回転が gesture イベントで届く
    type Gesture = Event & { scale: number; rotation: number; clientX: number; clientY: number };
    let last: [number, number] | null = null;
    const gesture = (name: string, f: (e: Gesture) => void) =>
      cv.addEventListener(name, (e) => { e.preventDefault(); f(e as Gesture); }, { passive: false });
    gesture('gesturestart', (e) => { if (!touches.size) { stop(); last = [e.scale || 1, e.rotation || 0]; } });
    gesture('gesturechange', (e) => {
      if (!last || touches.size) return;
      this.zoom(last[0] / e.scale, this.at(e));
      this.cam.y -= (((e.rotation || 0) - last[1]) * Math.PI) / 180;
      last = [e.scale, e.rotation || 0];
      this.draw();
    });
    gesture('gestureend', () => { last = null; });
    cv.addEventListener('keydown', (e) => {
      const step = ({ ArrowLeft: [-13, 0], ArrowRight: [13, 0], ArrowUp: [0, 10], ArrowDown: [0, -10] } as Record<string, [number, number]>)[e.key];
      if (step) { e.preventDefault(); this.turn(...step); }
      else if (e.key === '+' || e.key === '-') this.zoom(e.key === '+' ? 0.88 : 1.14, [0, 0]);
      else if (e.key === 'Escape') { this.select(null); this.onSelect(null); }
      this.draw();
    });
  }

  private focus(bar: Bar | null) {
    if (!bar) { this.view('all'); return; }
    const len = Math.hypot(...mix(bar.end, bar.start, -1)) / 1000;
    this.flyTo({ y: this.cam.y, p: this.cam.p, d: Math.max(3, len * 1.8), t: mix(mix(bar.start, bar.end, 1), [0, 0, 0], 0).map((v) => v / 2000) as Vec3 });
  }
}
