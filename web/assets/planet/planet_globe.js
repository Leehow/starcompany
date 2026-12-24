import * as THREE from './vendor/three/three.module.min.js';
import { biomeGroupForClass, seededPrng } from './planet_model.js';
import { drawHeraldryToCanvas } from './planet_heraldry.js';

const TAU = 2 * Math.PI;
const WIDTH = 1024;
const HEIGHT = WIDTH / 2;
const HOME = { yaw: 0, pitch: 0, distance: 2.95 };
const { clamp } = THREE.MathUtils;
let nextInstance = 1;

function releaseContext(gl) {
  try {
    if (gl && !gl.isContextLost?.()) gl.getExtension('WEBGL_lose_context')?.loseContext();
  } catch { /* A lost or partially initialized context may reject extensions. */ }
}

export function isWebGLAvailable() {
  let gl;
  try {
    const canvas = document.createElement('canvas');
    gl = canvas.getContext('webgl2') || canvas.getContext('webgl') || canvas.getContext('experimental-webgl');
    return !!gl && !gl.isContextLost?.();
  } catch {
    return false;
  } finally {
    releaseContext(gl);
  }
}

// SphereGeometry's seam is on -X. Both rasters start at the north pole.
// Hoist the longitude trig out of the inner loop, keeping texel-center sampling.
function eachDirection(visit) {
  const cos = new Float64Array(WIDTH);
  const sin = new Float64Array(WIDTH);
  for (let x = 0; x < WIDTH; x++) {
    const phi = (x + 0.5) / WIDTH * TAU;
    cos[x] = -Math.cos(phi);
    sin[x] = Math.sin(phi);
  }
  for (let y = 0; y < HEIGHT; y++) {
    const theta = (y + 0.5) / HEIGHT * Math.PI;
    const r = Math.sin(theta), py = Math.cos(theta);
    for (let x = 0; x < WIDTH; x++) {
      visit(cos[x] * r, py, sin[x] * r, y * WIDTH + x);
    }
  }
}

function smooth(a, b, value) {
  const t = clamp((value - a) / (b - a), 0, 1);
  return t * t * (3 - 2 * t);
}

function mix(a, b, t) {
  return a + (b - a) * t;
}

// Periodic 3D value lattice. No noise or color decision depends on a UV
// coordinate, so longitude wrapping and convergence at the poles are automatic.
function noiseField(random) {
  const grid = new Float32Array(64 ** 3);
  for (let i = 0; i < grid.length; i++) grid[i] = random() * 2 - 1;
  return (x, y, z) => {
    const i = Math.floor(x), j = Math.floor(y), k = Math.floor(z);
    const u = x - i, v = y - j, w = z - k;
    const a = u * u * (3 - 2 * u), b = v * v * (3 - 2 * v), c = w * w * (3 - 2 * w);
    const x0 = i & 63, x1 = (i + 1) & 63;
    const y0 = (j & 63) << 6, y1 = ((j + 1) & 63) << 6;
    const z0 = (k & 63) << 12, z1 = ((k + 1) & 63) << 12;
    return mix(
      mix(mix(grid[z0+y0+x0], grid[z0+y0+x1], a), mix(grid[z0+y1+x0], grid[z0+y1+x1], a), b),
      mix(mix(grid[z1+y0+x0], grid[z1+y0+x1], a), mix(grid[z1+y1+x0], grid[z1+y1+x1], a), b), c);
  };
}

function biomeFor(planetClass) {
  const key = String(planetClass).trim().toLowerCase();
  let group = biomeGroupForClass(key);
  if (['tundra', 'arctic', 'frozen'].includes(key)) group = 'ice';
  if (key === 'molten' || key === 'gas_giant') group = key;
  const tint = {
    continental: 0x60baff, ocean: 0x41d8ff, arid: 0xff994d,
    ice: 0x9aeaff, molten: 0xff5522, gas_giant: 0xffd098,
    default: key === 'toxic' ? 0xc0f652 : 0xb9b0a6,
  }[group];
  return { key, group, tint };
}

function surfaceMaps(seed, { key, group }) {
  // The model's string PRNG is FNV-1a followed by Mulberry32.
  const random = seededPrng(seed);
  const noise = noiseField(random);
  const lush = key === 'tropical' || key === 'gaia';
  const ocean = group === 'ocean';
  const salt = key === 'desert' ? 0xffedbc : 0xf1d5b3;
  const stormY = random() * 0.64 - 0.32;
  const stormZ = random() * 0.7 - 0.35;
  const craters = [];
  if (group === 'default') {
    for (let i = 0; i < 68; i++) {
      const y = random() * 2 - 1, r = Math.sqrt(1 - y * y), phi = TAU * random();
      const radius = 0.018 + 0.146 * random() ** 3;
      craters.push({ x: r * Math.cos(phi), y, z: r * Math.sin(phi), scale: 2 / (radius * radius) });
    }
  }

  const pixels = new Uint8ClampedArray(WIDTH * HEIGHT * 4);
  const elevation = new Float32Array(WIDTH * HEIGHT / 4);
  const roughness = new Float32Array(elevation.length);
  let red, green, blue;
  function paint(low, high, t) {
    t = clamp(t, 0, 1);
    red = mix(low >> 16, high >> 16, t);
    green = mix((low >> 8) & 255, (high >> 8) & 255, t);
    blue = mix(low & 255, high & 255, t);
  }
  function glaze(color, amount) {
    red = mix(red, color >> 16, amount);
    green = mix(green, (color >> 8) & 255, amount);
    blue = mix(blue, color & 255, amount);
  }

  eachDirection((x, y, z, i) => {
    // Warp plate boundaries first, then add progressively finer drainage,
    // folded ranges and scree. Offset octaves to decorrelate lattice axes.
    const wind = noise(3*x + 8, 3*y, 3*z);
    const wet = noise(4*x, 4*y + 11, 4*z);
    const u = x + 0.13 * wind, v = y + 0.11 * wet, w = z + 0.10 * noise(3*x, 3*y, 3*z + 7);
    const grain = noise(119*u, 119*v, 119*w);
    const fine = noise(55*u, 55*v, 55*w) + 0.54 * grain;
    const detail = noise(25*u, 25*v, 25*w) + 0.53 * fine;
    const hills = noise(12*u, 12*v, 12*w) + 0.54 * detail;
    const land = noise(2.5*u, 2.5*v, 2.5*w) + 0.56 * noise(5.7*u, 5.7*v, 5.7*w) + 0.31 * hills;
    const fold = noise(7*u + 23, 7*v, 7*w) + 0.32 * detail;
    const crest = 1 - Math.min(1, Math.abs(fold));
    const ridge = crest * crest * crest * crest;
    const latitude = Math.abs(y) + 0.058 * wet + 0.022 * hills;
    let h, rough, light = 1 + 0.055 * grain;

    if (group === 'continental' || ocean) {
      const level = ocean ? land * 0.61 + 0.35 * ridge - 0.69 : land - 0.095;
      const ice = smooth(lush ? 0.975 : 0.925, lush ? 0.99 : 0.94, latitude + fine * 0.009);
      if (level < 0) {
        const current = 0.045 * Math.sin(21 * land + 7 * wet + 2 * detail);
        paint(ocean ? 0x03133f : 0x061537, ocean ? 0x1163aa : 0x11548a,
          1 + level * 0.97 + 0.11 * wind + current + 0.05 * ridge);
        glaze(0x169da8, smooth(-0.27, -0.045, level) * 0.83);
        glaze(0x7df3d1, smooth(-0.077, -0.005, level));
        if (ocean) {
          const reef = 1 - smooth(0.004, 0.033, Math.abs(level + 0.09 + 0.04 * fine));
          glaze(0xa3ffea, reef * 0.78);
        }
        h = 0.14 + 0.006 * detail + 0.003 * ridge;
        rough = 0.225 + 0.044 * wet;
        light = 1 + 0.025 * grain;
      } else {
        const mountain = smooth(0.08, 0.62, level + 0.24 * hills) * (0.38 + 0.7 * ridge);
        const dry = smooth(-0.36, 0.65, 0.45 * level - wet + 0.25 * hills - (lush ? 0.42 : 0));
        paint(lush ? 0x074536 : 0x134634, lush ? 0x72b849 : 0x8fa846, 0.46 + hills * 0.51 + 0.19 * fine);
        glaze(0xd8ae5c, dry * 0.9);
        glaze(0xe8d594, 1 - smooth(0, 0.044, level));
        glaze(0x735948, smooth(0.13, 0.46, mountain));
        glaze(0xadb0a3, smooth(0.39, 0.73, mountain + 0.09 * fine));
        glaze(0xf8fbff, smooth(0.69, 0.83, mountain + latitude * 0.25 + 0.12 * detail));
        h = 0.17 + 0.12 * level + 0.52 * mountain + 0.043 * fine;
        rough = 0.86;
        light += 0.10 * fine + 0.08 * ridge;
      }
      glaze(0xe1f6ff, ice);
      h = mix(h, 0.26 + 0.04 * hills, ice);
      rough = mix(rough, 0.55, ice);
    } else if (group === 'arid') {
      const mesa = smooth(0.24, 0.30, land + 0.14 * hills);
      const ravine = 1 - smooth(0.012, 0.084, Math.abs(fold + 0.05 * fine));
      const dune = Math.sin(183 * (y + 0.3 * z) + 17 * wind + 5 * hills);
      const sand = smooth(-0.35, 0.51, wet - land * 0.58);
      paint(0x903c26, key === 'desert' ? 0xffcb6d : 0xed994c, 0.52 + hills * 0.38 + wind * 0.25);
      glaze(key === 'savanna' ? 0xb1a34d : 0xf5bd74, sand * (0.74 + 0.19 * dune));
      glaze(0x532b28, mesa * (0.66 + 0.12 * detail));
      glaze(0x461d20, ravine * 0.83);
      glaze(salt, 1 - smooth(-0.76, -0.54, land + 0.05 * fine));
      h = 0.38 + 0.16 * land + 0.21 * mesa - 0.19 * ravine + 0.037 * fine + 0.028 * dune * sand;
      rough = 0.91;
      light += 0.063 * Math.sin(52 * land + detail);
    } else if (group === 'ice') {
      const sheet = smooth(-0.38, 0.24, latitude - land + (key === 'tundra' ? -0.59 : -0.12));
      const crack = 1 - smooth(0.003, 0.05, Math.abs(fold));
      paint(0x273648, 0x8296a0, 0.42 + hills * 0.6);
      glaze(0xe0f5ff, sheet * (0.86 + 0.12 * ridge));
      glaze(0x70eaff, crack * 0.88);
      h = 0.32 + 0.16 * sheet + 0.20 * ridge - 0.21 * crack + 0.047 * detail;
      rough = 0.86 - 0.49 * sheet;
    } else if (group === 'molten') {
      const fissure = Math.abs(land + 0.12 * detail);
      paint(0x0e0b16, 0x584041, 0.42 + hills * 0.42);
      glaze(0xd12003, 1 - smooth(0.008, 0.15, fissure));
      glaze(0xff7808, 1 - smooth(0.005, 0.046, fissure));
      glaze(0xffed80, 1 - smooth(0, 0.015, fissure));
      h = 0.36 + 0.11 * hills + 0.16 * ridge - 0.25 * (1 - smooth(0, 0.09, fissure));
      rough = 0.68;
    } else if (group === 'gas_giant') {
      const dy = y - stormY, dz = (z - stormZ) * 0.63;
      const eye = Math.sqrt(dy * dy + dz * dz);
      const turn = 5.4 * (1 - smooth(0, 0.27, eye)) * smooth(0.24, 0.56, x);
      const band = stormY + dy * Math.cos(turn) - dz * Math.sin(turn) + 0.034 * wind + 0.009 * hills;
      paint(0x74373a, 0xf9d8a2, 0.58 + 0.31 * Math.sin(32 * band) + 0.21 * Math.sin(84 * band + wind));
      glaze(0x8298a2, smooth(0.44, 0.93, Math.sin(17 * band + 0.3 * detail)) * 0.72);
      glaze(0xc15d38, smooth(3.1, 5.4, turn));
      light = 1 + 0.055 * Math.sin(260 * band + 1.5 * fine) + 0.03 * grain;
      h = 0.5 + 0.009 * fine;
      rough = 0.94;
    } else {
      let impact = 0;
      for (const c of craters) {
        const d = (1 - x * c.x - y * c.y - z * c.z) * c.scale;
        if (d < 1.55) impact += 0.17 * (1 - smooth(0, 0.55, Math.abs(d - 1))) - 0.2 * (1 - smooth(0.35, 1, d));
      }
      paint(key === 'toxic' ? 0x39342b : 0x28232a, key === 'toxic' ? 0xc4ca54 : 0xc5ae96,
        0.47 + 0.36 * land + 0.2 * ridge + 0.13 * fine + impact);
      if (key === 'alpine') glaze(0xe7eff1, smooth(0.44, 0.83, land + ridge * 0.44));
      h = 0.35 + 0.15 * land + 0.23 * ridge + 0.075 * fine + impact;
      rough = 0.88;
    }

    pixels[4*i] = red * light;
    pixels[4*i+1] = green * light;
    pixels[4*i+2] = blue * light;
    pixels[4*i+3] = 255;
    // Box-filter the same four spherical samples into each relief/material texel.
    const j = (Math.floor(i / (2 * WIDTH)) * WIDTH + i % WIDTH) >> 1;
    elevation[j] += h * 255 / 4;
    roughness[j] += rough * 255 / 4;
  });

  function canvasFor(data, width) {
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = width / 2;
    const ctx = canvas.getContext('2d');
    const image = ctx.createImageData(width, canvas.height);
    if (data === pixels) image.data.set(data);
    else {
      for (let i = 0; i < data.length; i++) {
        image.data[4*i] = image.data[4*i+1] = image.data[4*i+2] = data[i];
        image.data[4*i+3] = 255;
      }
    }
    ctx.putImageData(image, 0, 0);
    return canvas;
  }
  return [canvasFor(pixels, WIDTH), canvasFor(elevation, WIDTH / 2), canvasFor(roughness, WIDTH / 2)]
    .map((canvas, i) => {
      const texture = new THREE.CanvasTexture(canvas);
      texture.wrapS = THREE.RepeatWrapping;
      if (i === 0) texture.colorSpace = THREE.SRGBColorSpace;
      return texture;
    });
}

function seedVector({ seedLat, seedLon }) {
  const r = Math.cos(seedLat), phi = seedLon + Math.PI;
  return new THREE.Vector3(-Math.cos(phi) * r, Math.sin(seedLat), Math.sin(phi) * r);
}

function nearestSeed(point, seeds) {
  let best = -2, index = -1;
  for (let i = 0; i < seeds.length; i++) {
    const dot = point.dot(seeds[i]);
    if (dot > best) { best = dot; index = i; }
  }
  return index;
}

// Equal-area Fibonacci samples avoid over-weighting polar texels. All cells,
// including neutral ones, compete for samples in the same frame as picking.
function districtCentroids(seeds) {
  if (seeds.length < 2) return seeds.map(seed => seed.clone());
  const sums = seeds.map(() => new THREE.Vector3());
  const point = new THREE.Vector3();
  const samples = 2048, goldenAngle = Math.PI * (3 - Math.sqrt(5));
  for (let i = 0; i < samples; i++) {
    const y = 1 - (2 * i + 1) / samples;
    const r = Math.sqrt(1 - y * y), phi = i * goldenAngle;
    point.set(r * Math.cos(phi), y, r * Math.sin(phi));
    sums[nearestSeed(point, seeds)].add(point);
  }
  return sums.map((sum, i) => sum.lengthSq() ? sum.normalize() : seeds[i].clone());
}

// A camera-facing quad cuts into the sphere at oblique angles. Preserve the
// projected anchor and size, but depth-test the whole badge just in front of
// the globe. Hemisphere visibility is handled in planet-local space below.
function crestDepth(shader) {
  shader.vertexShader = shader.vertexShader.replace('#include <logdepthbuf_vertex>', `
    vec4 front = projectionMatrix * vec4(0., 0., 1.05 - length(cameraPosition), 1.);
    gl_Position.z = front.z / front.w * gl_Position.w;
    #include <logdepthbuf_vertex>
  `);
}

// First plane: exact nearest seed at every texel center. Keep the two runners-up
// alongside it so the shader can resolve the bisectors at sub-texel precision,
// including triple junctions. Selection and color changes never touch this map.
function ownershipMap(seeds) {
  const size = WIDTH * HEIGHT;
  const Index = seeds.length <= 256 ? Uint8Array : Uint16Array;
  const planes = new Index(3 * size);
  const owners = planes.subarray(0, size);
  eachDirection((x, y, z, i) => {
    let a = -2, b = -2, c = -2, first = 0, second = 0, third = 0;
    for (let j = 0; j < seeds.length; j++) {
      const s = seeds[j];
      const d = x * s.x + y * s.y + z * s.z;
      if (d > a) {
        c = b; third = second;
        b = a; second = first;
        a = d; first = j;
      } else if (d > b) {
        c = b; third = second;
        b = d; second = j;
      } else if (d > c) {
        c = d; third = j;
      }
    }
    owners[i] = first;
    planes[size + i] = second;
    planes[2 * size + i] = third;
  });
  const texture = new THREE.DataTexture(planes, WIDTH, HEIGHT * 3, THREE.RedIntegerFormat,
    Index === Uint8Array ? THREE.UnsignedByteType : THREE.UnsignedShortType);
  texture.needsUpdate = true;
  return texture;
}

function districtMaterial() {
  return new THREE.ShaderMaterial({
    // Coincident with the surface. Only front faces of this convex sphere
    // are drawn, so depth comparisons would just introduce z-fighting.
    transparent: true, depthWrite: false, depthTest: false,
    uniforms: {
      cells: { value: null }, districts: { value: null },
      selected: { value: -1 }, hovered: { value: -1 }, dpr: { value: 1 },
    },
    vertexShader: `
      varying vec3 localPoint;
      varying vec2 coords;
      void main() {
        localPoint = position;
        coords = vec2(uv.x, 1.0 - uv.y);
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
      }`,
    fragmentShader: `
      varying vec3 localPoint;
      varying vec2 coords;
      uniform highp usampler2D cells;
      uniform sampler2D districts;
      uniform int selected, hovered;
      uniform float dpr;
      vec3 seed(int id) { return texelFetch(districts, ivec2(id, 0), 0).xyz; }
      float edgeDistance(vec3 p, vec3 delta, vec3 dx, vec3 dy) {
        if (dot(delta, delta) < 1e-12) return 1e5;
        vec2 slope = vec2(dot(dx, delta), dot(dy, delta));
        return abs(dot(p, delta)) / max(1e-8, length(slope) * dpr);
      }
      void main() {
        ivec2 size = textureSize(cells, 0) / ivec2(1, 3);
        ivec2 at = clamp(ivec2(coords * vec2(size)), ivec2(0), size - 1);
        ivec2 stepY = ivec2(0, size.y);
        int a = int(texelFetch(cells, at, 0).r);
        int b = int(texelFetch(cells, at + stepY, 0).r);
        int c = int(texelFetch(cells, at + 2 * stepY, 0).r);
        vec3 p = normalize(localPoint);
        vec3 dx = dFdx(p), dy = dFdy(p);
        if (dot(p, seed(b) - seed(a)) > 0.0) { int t = a; a = b; b = t; }
        if (dot(p, seed(c) - seed(a)) > 0.0) { int t = a; a = c; c = t; }
        float ab = edgeDistance(p, seed(a) - seed(b), dx, dy);
        float ac = edgeDistance(p, seed(a) - seed(c), dx, dy);
        float dist = min(ab, ac);
        int neighbor = ab < ac ? b : c;
        bool chosen = a == selected;
        bool selectedEdge = chosen || neighbor == selected;
        bool hot = a == hovered || neighbor == hovered;
        // The canvas blends in display space. Styles are supplied as sRGB.
        vec4 style = texelFetch(districts, ivec2(a, 1), 0);
        vec3 color = style.rgb;
        float alpha = chosen ? 0.56 : a == hovered ? 0.44 : 0.32;
        vec2 screen = gl_FragCoord.xy / dpr;
        float hatch = abs(mod(screen.x - screen.y, 10.0) - 5.0) * 0.7071;
        float dots = length(mod(screen, 8.0) - 4.0);
        if (style.w > 0.5) {
          float ink = 1.0 - smoothstep(0.45, 1.35, style.w < 1.5 ? hatch : dots);
          color = mix(color, vec3(0.88, 0.91, 0.93), ink * 0.82);
          alpha += ink * 0.23;
        }
        vec3 gold = vec3(236., 203., 130.) / 255.;
        vec3 bright = vec3(255., 241., 191.) / 255.;
        if (chosen) color = mix(color, bright, 0.12);
        if (selectedEdge) {
          float glow = 0.48 * exp(-0.32 * dist);
          color = mix(color, gold, glow);
          alpha += glow * 0.4;
        }
        float width = selectedEdge ? 1.55 : hot ? 1.02 : 0.76;
        float casing = 1.0 - smoothstep(width + 0.45, width + 1.45, dist);
        float line = 1.0 - smoothstep(width - 0.5, width + 0.5, dist);
        color = mix(color, vec3(0.065, 0.052, 0.09), casing * 0.88);
        color = mix(color, mix(gold, bright, selectedEdge ? 1.0 : hot ? 0.66 : 0.0), line);
        gl_FragColor = vec4(color, mix(mix(alpha, 0.88, casing), 1.0, line));
      }`,
  });
}

function atmosphereMaterial(sun) {
  return new THREE.ShaderMaterial({
    uniforms: { tint: { value: new THREE.Color() }, sun: { value: sun.position.clone().normalize() } },
    transparent: true, depthWrite: false, blending: THREE.AdditiveBlending,
    vertexShader: `
      varying vec3 n, eye;
      void main() {
        vec4 mv = modelViewMatrix * vec4(position, 1.);
        n = normalMatrix * normal;
        eye = -mv.xyz;
        gl_Position = projectionMatrix * mv;
      }`,
    fragmentShader: `
      uniform vec3 tint, sun;
      varying vec3 n, eye;
      void main() {
        vec3 normal = normalize(n);
        float mu = clamp(dot(normal, normalize(eye)), 0., 1.);
        // Project the view-normal angle back to the true surface limb.
        float r = 1.055 * sqrt(max(0., 1. - mu * mu));
        float fresnel = pow(1. - mu, 3.);
        float day = smoothstep(-0.65, 0.75, dot(normal, sun));
        float halo = exp(-abs(r - 1.) * (r < 1. ? 19. : 57.));
        float scatter = (0.64 * halo + 0.22 * fresnel) * (0.28 + 0.72 * day);
        vec3 hue = mix(tint, vec3(1.), day * halo * 0.46);
        gl_FragColor = vec4(hue, scatter * (1. - smoothstep(1.016, 1.055, r)));
        #include <colorspace_fragment>
      }`,
  });
}

function starField() {
  const random = seededPrng('StarCompany/stars');
  const positions = [], colors = [];
  for (let i = 0; i < 1250; i++) {
    positions.push((random() - 0.5) * 48, (random() - 0.5) * 24, -14 - random() * 7);
    const star = new THREE.Color(random() < 0.22 ? 0xffd8ac : 0xbddfff);
    colors.push(...star.multiplyScalar(0.06 + 0.94 * random() ** 5).toArray());
  }
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
  geometry.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
  return new THREE.Points(geometry, new THREE.PointsMaterial({
    vertexColors: true, size: 1.25, sizeAttenuation: false, transparent: true, opacity: 0.68, depthWrite: false,
  }));
}

export function createPlanetGlobe(containerEl, options = {}) {
  if (options.forceFallback || !containerEl || !isWebGLAvailable()) return null;

  let renderer, canvas, gl, observer, frame = null;
  let planetMesh, overlayMesh, atmosphere, accent;
  let planetKey, geometryKey, styleKey, maps = [], seeds = [], ids = [];
  let selectedId = null, hoveredId = null;
  let isRunning = false, isDisposed = false, rafCount = 0;
  const instanceId = nextInstance;
  const scene = new THREE.Scene();
  const crestGroup = new THREE.Group();
  const crestTextures = new Map();
  const cameraUnit = new THREE.Vector3();
  let centroids = [];
  const camera = new THREE.PerspectiveCamera(48, 1, 0.05, 50);
  const orbit = { ...HOME };
  const ray = new THREE.Raycaster();
  const ndc = new THREE.Vector2();
  const pointers = new Map();
  const listeners = [];
  let dragged = false;

  function listen(target, type, handler, settings) {
    target.addEventListener(type, handler, settings);
    listeners.push(() => target.removeEventListener(type, handler, settings));
  }

  function clearCrests() {
    for (const sprite of crestGroup.children) sprite.material.dispose();
    crestGroup.clear();
    for (const texture of crestTextures.values()) texture.dispose();
    crestTextures.clear();
  }

  function crestTexture(houseId, selected, hovered) {
    const key = `${houseId}|${selected ? 1 : 0}|${hovered ? 1 : 0}`;
    let texture = crestTextures.get(key);
    if (!texture) {
      const art = document.createElement('canvas');
      art.width = 224;
      art.height = 260;
      const ctx = art.getContext('2d', { willReadFrequently: true });
      drawHeraldryToCanvas(ctx, houseId, art.width, art.height, { selected, hovered });
      texture = new THREE.CanvasTexture(art);
      texture.colorSpace = THREE.SRGBColorSpace;
      crestTextures.set(key, texture);
    }
    return texture;
  }

  function setCrests(districts) {
    clearCrests();
    districts.forEach(({ kind, houseId, id }, i) => {
      if (kind !== 'noble' || !houseId) return;
      const sprite = new THREE.Sprite(new THREE.SpriteMaterial({
        transparent: true, depthTest: true, depthWrite: false, toneMapped: false,
      }));
      sprite.material.onBeforeCompile = crestDepth;
      sprite.userData = { districtId: id, houseId, centroidUnit: centroids[i] };
      sprite.position.copy(centroids[i]).multiplyScalar(1.045);
      sprite.renderOrder = 12;
      crestGroup.add(sprite);
    });
  }

  function updateCrests() {
    if (!crestGroup.children.length) return;
    planetMesh.worldToLocal(cameraUnit.copy(camera.position)).normalize();
    const baseScale = clamp(0.22 * orbit.distance / HOME.distance, 0.14, 0.32);
    for (const sprite of crestGroup.children) {
      const { districtId, houseId, centroidUnit } = sprite.userData;
      const facing = centroidUnit.dot(cameraUnit);
      sprite.material.opacity = smooth(0.08, 0.30, facing);
      sprite.visible = sprite.material.opacity > 0;
      const selected = districtId === selectedId;
      const hovered = !selected && districtId === hoveredId;
      if (sprite.userData.selected !== selected || sprite.userData.hovered !== hovered) {
        sprite.material.map = crestTexture(houseId, selected, hovered);
        sprite.userData.selected = selected;
        sprite.userData.hovered = hovered;
      }
      const scale = baseScale * (selected ? 1.24 : hovered ? 1.14 : 1);
      sprite.scale.set(scale, scale * 260 / 224, 1);
    }
  }

  function dispose() {
    if (isDisposed) return;
    isDisposed = true;
    isRunning = false;
    if (frame !== null) cancelAnimationFrame(frame);
    observer?.disconnect();
    for (const remove of listeners) remove();
    listeners.length = 0;
    for (const id of pointers.keys()) {
      if (canvas.hasPointerCapture?.(id)) canvas.releasePointerCapture(id);
    }
    pointers.clear();
    clearCrests();
    centroids = [];
    ids = [];
    seeds = [];
    const resources = new Set(maps);
    scene.traverse(object => {
      if (object.geometry) resources.add(object.geometry);
      if (object.material) resources.add(object.material);
      for (const uniform of Object.values(object.material?.uniforms || {})) {
        if (uniform.value?.isTexture) resources.add(uniform.value);
      }
    });
    for (const resource of resources) resource.dispose();
    scene.clear();
    maps = [];
    planetMesh = overlayMesh = atmosphere = accent = null;
    try { renderer?.dispose(); } catch { /* Context loss can interrupt driver cleanup. */ } finally {
      releaseContext(gl);
      canvas?.remove();
      gl = canvas = renderer = observer = null;
    }
  }

  function fail(error) {
    if (isDisposed) return;
    dispose();
    try { options.onError?.(error); } catch { /* The host may already be closing. */ }
  }

  // Coalesce a burst of pointer events into one draw. An idle dialog keeps
  // its exact pose without a continuous render loop or a background timer.
  function invalidate() {
    if (!isRunning || frame !== null) return;
    frame = requestAnimationFrame(() => {
      frame = null;
      if (!isRunning) return;
      rafCount++;
      try {
        updateCrests();
        renderer.render(scene, camera);
      } catch (error) { fail(error); }
    });
  }

  function resize() {
    if (isDisposed) return;
    const width = containerEl.clientWidth, height = containerEl.clientHeight;
    if (width <= 0 || height <= 0) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    renderer.setDrawingBufferSize(width, height, dpr);
    overlayMesh.material.uniforms.dpr.value = dpr;
    camera.aspect = width / height;
    camera.zoom = Math.min(1, camera.aspect);
    camera.updateProjectionMatrix();
    invalidate();
  }

  function applyOrbit() {
    // Longitude zero points along +X. Turn it toward the fixed +Z camera;
    // rotating the globe keeps the sun and star field fixed in screen space.
    planetMesh.rotation.set(orbit.pitch, orbit.yaw - Math.PI / 2, 0, 'XYZ');
    camera.position.z = orbit.distance;
    camera.updateMatrixWorld();
    planetMesh.updateMatrixWorld();
    invalidate();
  }

  function resetView() {
    if (isDisposed) return;
    Object.assign(orbit, HOME);
    applyOrbit();
    hover(null);
  }

  function setPlanet({ mapSeed, planetId, planetClass }) {
    const key = `${mapSeed}|${planetId}|${planetClass}`;
    if (isDisposed || key === planetKey) return;
    try {
      const biome = biomeFor(planetClass);
      const textures = surfaceMaps(`${mapSeed}:${planetId}:${planetClass}`, biome);
      for (const texture of maps) texture.dispose();
      maps = textures;
      const material = planetMesh.material;
      [material.map, material.bumpMap, material.roughnessMap] = maps;
      const molten = biome.group === 'molten';
      material.emissiveMap = molten ? material.map : null;
      material.emissive.setHex(molten ? 0xff7634 : 0);
      material.emissiveIntensity = molten ? 1.36 : 0;
      material.needsUpdate = true;
      atmosphere.material.uniforms.tint.value.setHex(biome.tint);
      accent.color.setHex(0x85baff).lerp(atmosphere.material.uniforms.tint.value, 0.55);
      planetKey = key;
      invalidate();
    } catch (error) { fail(error); }
  }

  function setSelection(id) {
    if (isDisposed || selectedId === id) return;
    selectedId = id;
    overlayMesh.material.uniforms.selected.value = ids.indexOf(id);
    invalidate();
  }

  function hover(id) {
    canvas.style.cursor = pointers.size ? 'grabbing' : id === null ? 'grab' : 'pointer';
    if (hoveredId === id) return;
    hoveredId = id;
    overlayMesh.material.uniforms.hovered.value = ids.indexOf(id);
    invalidate();
    options.onHoverDistrict?.(id);
  }

  function setDistricts(districts = [], { selectedId: selection = null, showOverlay = false } = {}) {
    if (isDisposed) return;
    const uniforms = overlayMesh.material.uniforms;
    if (!showOverlay || !Array.isArray(districts) || !districts.length) {
      if (!overlayMesh.visible) return;
      overlayMesh.visible = false;
      clearCrests();
      ids = [];
      seeds = [];
      selectedId = null;
      uniforms.selected.value = -1;
      hover(null);
      invalidate();
      return;
    }
    const signature = JSON.stringify(districts.map(d => [d.seedLat, d.seedLon]));
    const styles = JSON.stringify(districts.map(d => [d.id, d.color, d.pattern, d.kind, d.houseId]));
    if (overlayMesh.visible && geometryKey === signature && styleKey === styles) {
      setSelection(selection);
      return;
    }
    styleKey = styles;
    ids = districts.map(d => d.id);
    seeds = districts.map(seedVector);
    if (signature !== geometryKey) {
      const cells = ownershipMap(seeds);
      centroids = districtCentroids(seeds);
      uniforms.cells.value?.dispose();
      uniforms.cells.value = cells;
      geometryKey = signature;
      hover(null);
    }
    // Two rows, one column per district. Style swaps reuse the full index map.
    const count = ids.length;
    if (uniforms.districts.value?.image.width !== count) {
      uniforms.districts.value?.dispose();
      uniforms.districts.value = new THREE.DataTexture(new Float32Array(8 * count),
        count, 2, THREE.RGBAFormat, THREE.FloatType);
    }
    const data = uniforms.districts.value.image.data;
    const color = new THREE.Color();
    districts.forEach(({ color: tint, pattern }, i) => {
      seeds[i].toArray(data, 4 * i);
      const offset = 4 * (count + i);
      color.set(tint).convertLinearToSRGB().toArray(data, offset);
      data[offset + 3] = pattern === 'hatch' ? 1 : pattern === 'dots' ? 2 : 0;
    });
    uniforms.districts.value.needsUpdate = true;
    setCrests(districts);
    overlayMesh.visible = true;
    selectedId = selection;
    uniforms.selected.value = ids.indexOf(selection);
    if (!ids.includes(hoveredId)) hover(null);
    uniforms.hovered.value = ids.indexOf(hoveredId);
    invalidate();
  }

  function pick({ clientX, clientY }) {
    if (!overlayMesh.visible || !seeds.length) return null;
    const rect = canvas.getBoundingClientRect();
    if (!rect.width || !rect.height) return null;
    ndc.set(2 * (clientX - rect.left) / rect.width - 1, 1 - 2 * (clientY - rect.top) / rect.height);
    if (Math.abs(ndc.x) > 1 || Math.abs(ndc.y) > 1) return null;
    ray.setFromCamera(ndc, camera);
    // A wheel or release event can arrive before the pending frame. Raycast
    // the current pose, ignoring invisible sprites and transparent corners.
    updateCrests();
    crestGroup.updateMatrixWorld();
    for (const { object, uv } of ray.intersectObjects(crestGroup.children, false)) {
      if (!object.visible) continue;
      const art = object.material.map.image;
      const alpha = art.getContext('2d').getImageData(uv.x * art.width, (1 - uv.y) * art.height, 1, 1).data[3];
      if (alpha > 210) return object.userData.districtId;
    }
    const hit = ray.intersectObject(planetMesh, false)[0];
    if (!hit) return null;
    const local = planetMesh.worldToLocal(hit.point.clone()).normalize();
    return ids[nearestSeed(local, seeds)];
  }

  function zoom(factor) {
    orbit.distance = clamp(orbit.distance * factor, 1.65, 5.2);
    applyOrbit();
  }

  function pointerDown(ev) {
    if (ev.button !== 0) return;
    const { pointerId, clientX: x, clientY: y } = ev;
    if (!pointers.size) dragged = false;
    else dragged = true; // Pinch disqualifies every finger until the last release.
    pointers.set(pointerId, { x, y, startX: x, startY: y, travel: 0 });
    try { canvas.setPointerCapture(pointerId); } catch { /* Pointer already ended. */ }
    hover(null);
  }

  function pinchSpan() {
    const [a, b] = pointers.values();
    return Math.hypot(a.x - b.x, a.y - b.y);
  }

  function pointerMove(ev) {
    const p = pointers.get(ev.pointerId);
    if (!p) {
      if (!pointers.size && ev.pointerType !== 'touch') hover(pick(ev));
      return;
    }
    const span = pointers.size === 2 ? pinchSpan() : 0;
    const dx = ev.clientX - p.x, dy = ev.clientY - p.y;
    p.travel += Math.hypot(dx, dy);
    p.x = ev.clientX;
    p.y = ev.clientY;
    if (p.travel > 6) dragged = true;
    if (pointers.size === 1) {
      orbit.yaw += dx * 0.008;
      orbit.pitch = clamp(orbit.pitch + dy * 0.008, -1.32, 1.32);
      applyOrbit();
    } else if (span > 1) {
      const next = pinchSpan();
      if (next > 1) zoom(span / next);
    }
  }

  function pointerEnd(ev) {
    const p = pointers.get(ev.pointerId);
    if (!p) return;
    pointers.delete(ev.pointerId);
    if (pointers.size) return;
    const released = ev.type === 'pointerup';
    const id = released ? pick(ev) : null;
    hover(ev.pointerType === 'touch' ? null : id);
    if (!dragged && id !== null && p.travel + Math.hypot(ev.clientX - p.x, ev.clientY - p.y) <= 6
        && Math.hypot(ev.clientX - p.startX, ev.clientY - p.startY) <= 6) {
      options.onSelectDistrict?.(id);
    }
  }

  try {
    canvas = document.createElement('canvas');
    // The vendored r170 renderer requires WebGL2. Keep the context accessible
    // even if construction fails before the renderer can be assigned.
    gl = canvas.getContext('webgl2', { alpha: true, antialias: true });
    if (!gl) throw new Error('WebGL2 unavailable');
    renderer = new THREE.WebGLRenderer({ canvas, context: gl, alpha: true, antialias: true });
    Object.assign(canvas.style, { display: 'block', width: '100%', height: '100%', touchAction: 'none', cursor: 'grab' });

    const sun = new THREE.DirectionalLight(0xfff4df, 3.45);
    sun.position.set(-4.2, 3.1, 3.4);
    accent = new THREE.DirectionalLight(0x85baff, 1.3);
    accent.position.set(3.8, 0.7, -4.1);
    scene.add(sun, accent, new THREE.HemisphereLight(0xd3e8ff, 0x9185a6, 0.64), starField());

    const sphere = new THREE.SphereGeometry(1, 128, 80);
    planetMesh = new THREE.Mesh(sphere, new THREE.MeshStandardMaterial({ bumpScale: 0.012 }));
    scene.add(planetMesh);
    overlayMesh = new THREE.Mesh(sphere, districtMaterial());
    overlayMesh.visible = false;
    overlayMesh.renderOrder = 1;
    planetMesh.add(overlayMesh, crestGroup);
    atmosphere = new THREE.Mesh(sphere, atmosphereMaterial(sun));
    atmosphere.scale.setScalar(1.055);
    atmosphere.renderOrder = 2;
    scene.add(atmosphere);

    listen(canvas, 'pointerdown', pointerDown);
    listen(canvas, 'pointermove', pointerMove);
    for (const type of ['pointerup', 'pointercancel', 'lostpointercapture']) listen(canvas, type, pointerEnd);
    listen(canvas, 'pointerleave', () => { if (!pointers.size) hover(null); });
    listen(canvas, 'wheel', ev => {
      ev.preventDefault();
      const unit = ev.deltaMode === 1 ? 16 : ev.deltaMode === 2 ? canvas.clientHeight : 1;
      zoom(Math.exp(ev.deltaY * unit * 0.001));
      if (!pointers.size) hover(pick(ev));
    }, { passive: false });
    listen(canvas, 'webglcontextlost', ev => {
      ev.preventDefault();
      fail(new Error('WebGL context lost'));
    });
    containerEl.appendChild(canvas);
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(resize);
      observer.observe(containerEl);
    } else {
      listen(window, 'resize', resize);
    }
    isRunning = true;
    applyOrbit();
    resize();
  } catch (error) {
    fail(error);
    return null;
  }

  nextInstance++;
  return {
    instanceId, mode: 'webgl', setPlanet, setDistricts, setSelection, resetView, resize, dispose,
    getCameraState: () => ({ ...orbit }),
    getStats: () => ({
      instanceId, mode: 'webgl', isRunning, isDisposed, rafCount,
      crestCount: crestGroup.children.length,
      rendererGeometries: renderer?.info.memory.geometries ?? 0,
      rendererTextures: renderer?.info.memory.textures ?? 0,
    }),
  };
}
