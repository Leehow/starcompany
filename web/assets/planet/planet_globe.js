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
function eachDirection(visit, width = WIDTH) {
  const cos = new Float64Array(width);
  const sin = new Float64Array(width);
  for (let x = 0; x < width; x++) {
    const phi = (x + 0.5) / width * TAU;
    cos[x] = -Math.cos(phi);
    sin[x] = Math.sin(phi);
  }
  for (let y = 0; y < width/2; y++) {
    const theta = (y + 0.5) / width * TAU;
    const r = Math.sin(theta), py = Math.cos(theta);
    for (let x = 0; x < width; x++) {
      visit(cos[x] * r, py, sin[x] * r, y * width + x);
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
  const grid = new Float32Array(32 ** 3);
  for (let i = 0; i < grid.length; i++) grid[i] = random() * 2 - 1;
  return (x, y, z) => {
    const i = Math.floor(x), j = Math.floor(y), k = Math.floor(z);
    const u = x - i, v = y - j, w = z - k;
    const a = u * u * (3 - 2 * u), b = v * v * (3 - 2 * v), c = w * w * (3 - 2 * w);
    const x0 = i & 31, x1 = (i + 1) & 31;
    const y0 = (j & 31) << 5, y1 = ((j + 1) & 31) << 5;
    const z0 = (k & 31) << 10, z1 = ((k + 1) & 31) << 10;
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

// Class defaults are for pre-profile views. A supplied zero (e.g. airless
// cloud cover) is meaningful, so never default individual fields by truthiness.
function legacySurface({ key, group }) {
  const lush = key === 'tropical' || key === 'gaia';
  const [landform, climate, sea, temp, moisture, clouds, ice] = ({
    continental: ['continents', lush ? 'tropical_lush' : 'temperate_humid', 5500, lush ? 230 : 148, lush ? 8200 : 5700, 4100, 1100],
    ocean: ['archipelago', 'oceanic_mild', 8200, 175, 7900, 5300, 700],
    arid: key === 'savanna' ? ['pangaea', 'savanna_warm', 3100, 235, 4000, 2400, 300]
      : ['rift_canyons', 'arid_steppe', key === 'desert' ? 400 : 1200, 280, 1600, 1200, 0],
    ice: key === 'tundra' ? ['continents', 'boreal_cold', 4100, -25, 4100, 3200, 4100]
      : ['ice_shell', 'polar_frigid', 2100, -350, 3600, 2600, 8600],
    molten: ['magma_crust', 'volcanic_torrid', 0, 2600, 0, 2200, 0],
    gas_giant: ['gas_bands', 'gas_storm', 0, -900, 0, 9300, 0],
    default: key === 'toxic' ? ['cratered_rock', 'toxic_haze', 1200, 940, 2700, 7100, 0]
      : key === 'alpine' ? ['continents', 'boreal_cold', 3200, 40, 4600, 3500, 2900]
      : ['cratered_rock', 'barren_vacuum', 0, -360, 0, 0, 0],
  })[group];
  return {
    landform, climate, plate_count: 11, sea_level_bp: sea, mean_temp_deci_c: temp,
    moisture_bp: moisture, cloud_cover_bp: clouds, ice_cap_bp: ice,
    axial_tilt_deci_deg: 234, vulcanism_bp: group === 'molten' ? 9100 : 5100,
  };
}

// Sample broad fields at 1/8 resolution, including both poles. Longitude
// wraps in every pass, including the upwind fetch and bilinear reconstruction.
const GRID = WIDTH / 8;
const FIELD_SIZE = GRID * (GRID / 2 + 1);

function spherePoint(y, angle) {
  const r = Math.sqrt(1 - y*y);
  return new THREE.Vector3(r * Math.cos(angle), y, r * Math.sin(angle));
}

function tectonics(random, profile) {
  const form = profile.landform;
  const count = clamp(profile.plate_count, 8, 14);
  const phase = random() * TAU;
  const axis = spherePoint(random() * 0.46 - 0.23, phase);
  const continents = [];
  const n = 3 + Math.floor(random() * 3);
  for (let i = 0; i < n; i++) {
    continents.push(spherePoint((i % 2 ? 1 : -1) * (0.16 + random() * 0.46), phase + TAU * i / n));
  }
  function relief(x, y, z) {
    const a = x*axis.x + y*axis.y + z*axis.z;
    switch (form) {
      case 'pangaea': return 0.74 * a;
      case 'twin_continents': return 1.32 * (Math.abs(a) - 0.5);
      case 'inland_sea': return 0.48 - 1.65 * Math.abs(a - 0.3);
      case 'continents': {
        let nearest = -1;
        for (const c of continents) nearest = Math.max(nearest, x*c.x + y*c.y + z*c.z);
        return 1.85 * (nearest - 0.7);
      }
      case 'archipelago': return 0.15 * Math.abs(a);
      case 'rift_canyons': return 0.24 * (1 - y*y);
      default: return 0;
    }
  }
  const plates = [];
  for (let i = 0; i < count; i++) {
    const p = spherePoint(1 - 2 * (i + 0.25 + random()*0.5) / count, phase + i*2.39996 + random()*0.7);
    const drift = spherePoint(random()*2 - 1, TAU*random()).projectOnPlane(p).setLength(0.45 + random()*0.55);
    const bias = relief(p.x, p.y, p.z) * 0.24 + (random() - 0.5) * 0.38;
    plates.push({ p, drift, bias });
  }
  // Relative velocity along the great-circle bisector normal. Swapping
  // neighbors reverses both vectors, so stress is continuous across the fault.
  const borders = plates.map(a => plates.map(b => {
    const delta = b.p.clone().sub(a.p);
    const scale = 1 / (delta.length() || 1);
    const stress = a.drift.clone().sub(b.drift).dot(delta) * scale;
    return { scale, stress };
  }));
  return { plates, borders, relief };
}

// Elevation relative to the shoreline and characteristic T/RH near each
// regional seed. Retain regional variation within each biome.
function regionAnchors(profile) {
  const targets = {
    deep_ocean: [-0.62], coastal_shelf: [-0.067], fertile_plains: [0.12, 16, 0.59],
    temperate_forest: [0.22, 12, 0.8], rainforest: [0.18, 26, 0.91],
    savanna_grass: [0.2, 24, 0.38], arid_desert: [0.24, 29, 0.12],
    highland_mesa: [0.53], alpine_mountains: [0.86, -5], frozen_tundra: [0.17, -3],
    glacial_ice: [0.26, -22], volcanic_rift: [-0.25], barren_crater: [0.08], gas_vortex: [0],
  };
  return (profile.regions ?? []).map(r => {
    const p = seedVector({ seedLat: r.seed_lat_mrad / 1000, seedLon: r.seed_lon_mrad / 1000 });
    const [level, temp, wet] = targets[r.terrain] ?? [];
    const h = (r.elevation_bp - profile.sea_level_bp) / 10000;
    return {
      p, kind: r.terrain, height: mix(h, level ?? h, 0.8),
      temp: mix(r.temp_deci_c / 10, temp ?? r.temp_deci_c / 10, 0.68),
      wet: mix(r.moisture_bp / 10000, wet ?? r.moisture_bp / 10000, 0.65),
    };
  });
}

function climateGrid(profile, random, noise, anchors) {
  const { plates, borders, relief } = tectonics(random, profile);
  const form = profile.landform, activity = profile.vulcanism_bp / 10000;
  const tilt = profile.axial_tilt_deci_deg / 450;
  const sea = profile.sea_level_bp / 10000;
  const height = new Float32Array(FIELD_SIZE), weight = new Float32Array(FIELD_SIZE);
  const temp = new Float32Array(FIELD_SIZE), wet = new Float32Array(FIELD_SIZE);
  const fault = new Float32Array(FIELD_SIZE), folds = new Float32Array(FIELD_SIZE);
  const weather = new Float32Array(FIELD_SIZE), owner = new Uint8Array(FIELD_SIZE);
  const histogram = new Float64Array(2048);
  let area = 0;
  for (let row = 0; row <= GRID/2; row++) {
    const y = Math.cos(row*TAU/GRID), r = Math.sqrt(1 - y*y);
    for (let col = 0; col < GRID; col++) {
      const i = row*GRID + col, phi = col*TAU/GRID;
      const x = -Math.cos(phi)*r, z = Math.sin(phi)*r;
      const wind = noise(3*x+8, 3*y, 3*z), rain = noise(4*x, 4*y+11, 4*z);
      const hills = noise(13*x, 13*y, 13*z) + 0.5*noise(26*x, 26*y, 26*z);
      const u = x + 0.16*wind + 0.045*hills, v = y + 0.14*rain - 0.05*hills;
      const w = z + 0.16*noise(3*x, 3*y, 3*z+7) + 0.06*noise(11*x, 11*y, 11*z);
      let first = 0, second = 0, best = -3, next = -3;
      for (let j = 0; j < plates.length; j++) {
        const p = plates[j].p, dot = u*p.x + v*p.y + w*p.z;
        if (dot > best) {
          next = best; second = first;
          best = dot; first = j;
        } else if (dot > next) { next = dot; second = j; }
      }
      const { scale, stress } = borders[first][second];
      const distance = (best - next)*scale;
      const belt = 1 - smooth(0, 0.19, distance);
      const rift = 1 - smooth(0, 0.074, distance);
      const lift = belt*Math.max(0, stress)*(0.36 + activity*0.72);
      const trench = rift*Math.max(0, -stress);
      const bias = mix(plates[first].bias, plates[second].bias, 0.5*belt);
      const rock = noise(2.8*u, 2.8*v, 2.8*w) + 0.57*noise(6*u, 6*v, 6*w);
      const fold = Math.abs(noise(8*u+23, 8*v, 8*w) + 0.26*hills);
      let h = relief(u, v, w) + bias + 0.48*rock + 0.23*hills;
      if (form === 'archipelago') {
        const arc = 1 - smooth(0.01, 0.12, Math.abs(distance - 0.085));
        h = 0.3*h + 0.46*hills + arc*(0.52 + 0.45*rock) - 0.24*rift;
      } else if (form === 'rift_canyons') {
        h += 0.28*smooth(-0.12, 0.04, rock) - 0.54*rift - 0.24*(1 - smooth(0, 0.09, fold));
      }
      h += lift*(0.46 + 0.68*(1 - smooth(0, 0.48, fold))) - 0.57*trench;
      owner[i] = first;
      fault[i] = distance / (1 + 0.48*trench);
      folds[i] = lift + 0.13*(1 - smooth(0, 0.4, fold));
      weather[i] = wind;
      // Compact cosine kernels evaluated on the unwarped sphere. Only the
      // immediate neighborhood is pinned, preserving the large-scale relief.
      let strength = 0, level = 0, heat = 0, water = 0;
      for (const a of anchors) {
        const d = x*a.p.x + y*a.p.y + z*a.p.z;
        if (d <= 0.83) continue;
        const k = (d - 0.83) / 0.17, influence = k*k*k*k;
        strength += influence;
        level += a.height*influence;
        heat += a.temp*influence;
        water += a.wet*influence;
        if (a.kind === 'alpine_mountains') folds[i] += 0.72*influence;
      }
      const pin = Math.min(0.98, strength);
      const norm = strength ? pin/strength : 0;
      weight[i] = 1 - pin;
      height[i] = h*weight[i] + level*norm;
      // Solve for the sea threshold at which this point goes underwater.
      // cos(latitude) prevents oversampling the poles in the area quantile.
      histogram[clamp(Math.floor(1024 + 256*height[i]/weight[i]), 0, 2047)] += r;
      area += r;
      const lat = Math.abs(y + 0.075*wind);
      const itcz = 1 - smooth(0.02, 0.26, lat);
      const subtropical = 1 - smooth(0.05, 0.25, Math.abs(lat - 0.46));
      temp[i] = (profile.mean_temp_deci_c/10 + (0.33 - y*y)*(34 + 12*tilt) + 4*rain)*weight[i] + heat*norm;
      wet[i] = (profile.moisture_bp/10000 + 0.16*itcz - 0.22*subtropical + 0.24*rain + 0.08*hills)*weight[i] + water*norm;
    }
  }
  let target = sea*area, bin = 0;
  while (bin < histogram.length-1 && target > histogram[bin]) target -= histogram[bin++];
  const datum = (bin - 1024 + 0.5)/256;
  for (let i = 0; i < height.length; i++) {
    height[i] = sea === 0 ? Math.max(0.04, 0.34 + 0.48*height[i])
      : sea === 1 ? Math.min(-0.06, -0.45 + 0.35*height[i]) : (height[i] - datum*weight[i]) / (1 + Math.abs(datum)*1.45*weight[i]);
  }

  // Trade winds reverse in the mid-latitude westerlies. Trace the upwind
  // ridge and nearest water along each parallel, fading the fetch at the poles.
  for (let row = 0; row <= GRID/2; row++) {
    const lat = Math.abs(Math.cos(row*TAU/GRID));
    const west = smooth(0.39, 0.58, lat)*(1 - smooth(0.82, 0.95, lat));
    for (let col = 0; col < GRID; col++) {
      const base = row*GRID, i = base + col, h = Math.max(0, height[i]);
      let eastPeak = 0, westPeak = 0, water = 0;
      for (let step = 1; step <= 7; step++) {
        const east = height[base + ((col + step) & (GRID-1))];
        const westward = height[base + ((col - step) & (GRID-1))];
        const fetch = 1 - step/8;
        if (east < 0 || westward < 0) water = Math.max(water, fetch);
        eastPeak = Math.max(eastPeak, (east - h)*fetch);
        westPeak = Math.max(westPeak, (westward - h)*fetch);
      }
      const shadow = smooth(0.055, 0.61, mix(eastPeak, westPeak, west));
      wet[i] += (0.16*water - 0.38*shadow)*weight[i]*(1 - smooth(0.95, 1, lat));
      temp[i] -= h*15*weight[i];
    }
  }
  return { height, wet, temp, folds, fault, weather, owner };
}

// Local east/north coordinates keep storms elliptical across the date line.
// Gas vortices use the regional centers. Cloud cyclones favor mid-latitudes.
function vortices(random, gas, anchors) {
  const storms = [];
  for (let i = 0; i < (gas ? 6 : 12); i++) {
    const y = (i%2 ? -1 : 1)*(0.42 + random()*0.38);
    const p = gas && anchors[i]?.kind === 'gas_vortex' ? anchors[i].p : spherePoint(y, random()*TAU);
    const east = new THREE.Vector3(p.z, 0, -p.x).normalize();
    const north = p.clone().cross(east);
    storms.push({ p, east, north, radius: gas ? 0.36 : 0.29 + 0.16*random() });
  }
  return storms;
}

function cloudField(grid, random, anchors, gas) {
  const canvas = document.createElement('canvas');
  canvas.width = WIDTH/2;
  canvas.height = HEIGHT/2;
  const ctx = canvas.getContext('2d');
  const image = ctx.createImageData(canvas.width, canvas.height);
  const storms = vortices(random, gas, anchors);
  const jets = new Float32Array(FIELD_SIZE);
  for (let row = 0; row <= GRID/2; row++) {
    const y = Math.cos(row*TAU/GRID), r = Math.sqrt(1-y*y);
    for (let col = 0; col < GRID; col++) {
      const i = row*GRID + col, x = -Math.cos(col*TAU/GRID)*r, z = Math.sin(col*TAU/GRID)*r;
      let band = y + grid.weather[i]*(gas ? 0.036 : 0.115);
      for (const { p, east, north, radius } of storms) {
        if (x*p.x + y*p.y + z*p.z < 1 - radius*radius*(gas ? 2.3 : 1)) continue;
        const a = (x*east.x + z*east.z)*(gas ? 0.52 : 1);
        const b = x*north.x + y*north.y + z*north.z;
        const d = Math.sqrt(a*a + b*b)/radius;
        if (d >= 1) continue;
        const turn = (p.y < 0 ? -1 : 1)*(gas ? 5.1 : 7.4)*(1 - smooth(0, 1, d));
        band += b*(Math.cos(turn) - 1) + a*Math.sin(turn);
      }
      jets[i] = band;
    }
  }
  return { ctx, image, jets };
}

function sample(field, a, b, u, v) {
  return mix(mix(field[a], field[b], u), mix(field[a+GRID], field[b+GRID], u), v);
}

// Index impact bowls by latitude so even the smallest rims can be sampled
// at relief resolution without testing every crater at every pixel.
function craterRows(random, anchors) {
  const rows = Array.from({ length: HEIGHT/2 }, () => []);
  for (let i = 0; i < 180; i++) {
    const p = anchors[i]?.kind === 'barren_crater' ? anchors[i].p : spherePoint(random()*2-1, TAU*random());
    const radius = 0.014 + 0.14*random()**4;
    const crater = { p, scale: 2/(radius*radius) };
    const center = Math.acos(p.y)*HEIGHT/TAU, span = radius*1.3*HEIGHT/TAU;
    for (let row = Math.max(0, Math.floor(center-span)); row < Math.min(HEIGHT/2, center+span); row++) {
      rows[row].push(crater);
    }
  }
  return rows;
}

// Interpolate packed sRGB, keeping the red and blue lanes independent.
function blend(low, high, t) {
  return blend256(low, high, (clamp(t, 0, 1)*256) | 0);
}

function blend256(low, high, b) {
  const a = 256-b;
  const rb = (Math.imul(low & 0xff00ff, a) + Math.imul(high & 0xff00ff, b)) >>> 8;
  const g = ((low & 0x00ff00)*a + (high & 0x00ff00)*b) >>> 8;
  return (rb & 0xff00ff) | (g & 0x00ff00);
}

// Reconstruct between material texel centers with a final, full-resolution
// octave of spherical grain. The same grain perturbs the sample footprint.
function albedoPixels(base, seed) {
  const pixels = new Uint8ClampedArray(WIDTH*HEIGHT*4);
  const cos = new Float32Array(WIDTH), sin = new Float32Array(WIDTH);
  for (let col = 0; col < WIDTH; col++) {
    const phi = (col + 0.5)*TAU/WIDTH;
    cos[col] = -Math.cos(phi);
    sin[col] = Math.sin(phi);
  }
  for (let row = 0; row < HEIGHT; row++) {
    const theta = (row + 0.5)*TAU/WIDTH;
    const radius = 181*Math.sin(theta);
    const rowSeed = seed ^ Math.imul(Math.floor(181*Math.cos(theta)), 19349663);
    const top = Math.max(0, (row - 1) >> 1)*(WIDTH/2);
    const bot = Math.min(HEIGHT/2-1, (row + 1) >> 1)*(WIDTH/2);
    for (let col = 0; col < WIDTH; col++) {
      const l = ((col - 1) >> 1) & (WIDTH/2-1), r = (l+1) & (WIDTH/2-1);
      const cell = rowSeed ^ Math.imul(Math.floor(radius*cos[col]), 73856093)
        ^ Math.imul(Math.floor(radius*sin[col]), 83492791);
      const grain = Math.imul(cell ^ (cell >>> 13), 0x5bd1e995) >> 26;
      const u = 200 - (col&1)*144 + grain;
      const v = 200 - (row&1)*144 - grain;
      const color = blend256(blend256(base[top+l], base[top+r], u), blend256(base[bot+l], base[bot+r], u), v);
      const light = 1 + grain*0.0044;
      const i = 4*(row*WIDTH + col);
      pixels[i] = (color >> 16)*light;
      pixels[i+1] = ((color >> 8) & 255)*light;
      pixels[i+2] = (color & 255)*light;
      pixels[i+3] = 255;
    }
  }
  return pixels;
}

function surfaceMaps(seedKey, profile, cities) {
  const random = seededPrng(seedKey), noise = noiseField(random);
  const anchors = regionAnchors(profile);
  const form = profile.landform, gas = form === 'gas_bands', lava = form === 'magma_crust';
  const toxic = profile.climate === 'toxic_haze', barren = profile.climate === 'barren_vacuum';
  const iceCap = profile.ice_cap_bp / 10000, activity = profile.vulcanism_bp / 10000;
  const grid = climateGrid(profile, random, noise, anchors);
  const impacts = form === 'cratered_rock' ? craterRows(random, anchors) : null;
  const cover = profile.cloud_cover_bp / 10000;
  const sky = cover >= 0.04 || gas ? cloudField(grid, random, anchors, gas) : null;
  const base = new Uint32Array(WIDTH*HEIGHT/4);
  const bump = new Uint8ClampedArray(WIDTH*HEIGHT/4);
  const roughness = new Uint8ClampedArray(bump.length*4);
  const glow = new Uint8ClampedArray(bump.length*4);
  eachDirection((x, y, z, i) => {
    const row = Math.floor(i / (WIDTH/2)), col = i % (WIDTH/2);
    const a = (row >> 2)*GRID + (col >> 2);
    const b = (col >> 2) === GRID-1 ? a-GRID+1 : a+1;
    const u = 0.125 + (col&3)*0.25, v = 0.125 + (row&3)*0.25;
    const grain = noise(87*x, 87*y, 87*z);
    const fine = noise(45*x, 45*y, 45*z) + 0.5*grain;
    const wind = sample(grid.weather, a,b,u,v);
    const relief = sample(grid.height, a,b,u,v);
    const level = profile.sea_level_bp === 0 ? Math.max(0.015, relief + 0.06*fine)
      : profile.sea_level_bp === 10000 ? Math.min(-0.025, relief + 0.06*fine) : relief + 0.092*fine;
    const folds = sample(grid.folds, a,b,u,v);
    const ridge = 1 - smooth(0, 0.54, Math.abs(fine + 0.36*wind));
    const mountain = folds*(0.45 + 0.62*ridge) + 0.48*smooth(0.42, 0.93, level)*(0.6 + 0.52*ridge);
    const tempC = sample(grid.temp, a,b,u,v) - 17*mountain - 1.3*fine;
    const moisture = sample(grid.wet, a,b,u,v) + 0.065*fine;
    let color, h, rough, light = 1 + 0.085*grain, heat = 0, urban = 0;
    const jet = sky ? sample(sky.jets, a,b,u,v) : 0;
    if (cover >= 0.04) {
      const vapor = noise(6*x, 15*jet, 6*z) + 0.56*noise(21*x, 43*jet, 21*z);
      const itcz = 1 - smooth(0.01, 0.24, Math.abs(y));
      const density = smooth(0.08, 0.86, vapor + 0.37*grain + 0.32*itcz + 0.18*moisture);
      const data = sky.image.data;
      data[4*i] = data[4*i+1] = data[4*i+2] = 255;
      data[4*i+3] = 255*cover*density;
    }
    if (gas) {
      const band = jet + 0.005*fine;
      color = blend(0x78363a, 0xffdfa9, 0.56 + 0.33*Math.sin(32*band) + 0.21*Math.sin(84*band + wind));
      color = blend(color, 0x7294a9, smooth(0.4, 0.96, Math.sin(17*band + 0.3*fine))*0.79);
      light += 0.068*Math.sin(238*band + 1.4*fine);
      h = 0.5 + 0.01*fine;
      rough = 0.94;
    } else if (lava || form === 'ice_shell') {
      // Interpolate signed distances across the bisector so even sub-grid
      // faults remain unbroken on the ice and lava maps.
      const { owner, fault } = grid;
      const plate = owner[a];
      const top = mix(fault[a], owner[b] === plate ? fault[b] : -fault[b], u);
      const bottom = mix(owner[a+GRID] === plate ? fault[a+GRID] : -fault[a+GRID],
        owner[b+GRID] === plate ? fault[b+GRID] : -fault[b+GRID], u);
      const crack = Math.abs(mix(top, bottom, v) + 0.012*fine);
      const secondary = Math.abs(wind + 0.24*relief + 0.014*fine);
      if (lava) {
        const d = Math.min(crack, 0.014 + 1.18*secondary);
        heat = 1 - smooth(0.006, 0.026 + 0.016*activity, d);
        color = blend(0x100e19, 0x645153, 0.26 + 0.36*fine + 0.44*level + 0.34*mountain);
        color = blend(color, 0xb12409, 1 - smooth(0.008, 0.106, d));
        color = blend(color, 0xff820c, heat);
        h = 0.34 + 0.21*level + 0.2*mountain - 0.26*heat + 0.071*fine;
        rough = 0.78;
      } else {
        const seam = 1 - smooth(0.003, 0.039, Math.min(crack, 2.1*secondary));
        const sheet = smooth(-0.32, 0.54, iceCap - 0.42 + 0.35*level - tempC/90 + 0.16*fine);
        color = blend(0x1b415e, 0xb8e2f4, 0.21 + 0.56*sheet + 0.19*wind);
        color = blend(color, 0xf2fbff, sheet*(0.36 + 0.28*ridge));
        color = blend(color, 0x164365, 0.94*seam);
        h = 0.27 + 0.23*sheet + 0.21*mountain + 0.13*ridge - 0.28*seam;
        rough = 0.81 - 0.46*sheet;
      }
    } else if (barren || toxic || impacts) {
      let impact = 0;
      if (impacts) for (const { p, scale } of impacts[row]) {
        const d = (1 - x*p.x - y*p.y - z*p.z)*scale;
        if (d < 1.55) impact += 0.26*(1 - smooth(0, 0.5, Math.abs(d-1))) - 0.2*(1 - smooth(0.3, 1, d));
      }
      color = blend(toxic ? 0x39342b : 0x28232a, toxic ? 0xc4ca54 : 0xc5ae96,
        0.29 + 0.48*level + 0.26*mountain + 0.13*fine + impact);
      h = 0.28 + 0.25*level + 0.24*mountain + 0.06*fine + impact;
      rough = 0.89;
    } else {
      const polar = iceCap > 0 ? smooth(0.97-iceCap, 1.04-iceCap, Math.abs(y) + 0.046*wind + 0.018*fine) : 0;
      const ice = Math.max(1 - smooth(-14, -5, tempC), polar*(1 - smooth(-3, 6, tempC)));
      if (level < 0) {
        color = blend(0x031031, 0x1265a0, 1 + level*1.23 + 0.11*wind + 0.04*fine);
        color = blend(color, 0x129da6, smooth(-0.22, -0.055, level));
        color = blend(color, 0x86efd2, smooth(-0.082, 0, level));
        if (form === 'archipelago') {
          const reef = 1 - smooth(0.003, 0.026, Math.abs(level + 0.072 + 0.019*grain));
          color = blend(color, 0xbcffe8, reef*0.86);
        }
        h = 0.13 + 0.006*fine;
        rough = 0.24 + 0.04*wind;
        light = 1 + 0.027*grain;
      } else {
        const rock = smooth(0.27, 0.65, mountain + 0.23*level + 0.065*fine);
        const desert = 1 - smooth(0.2, 0.35, moisture);
        const valley = (1 - smooth(0, 0.063, Math.abs(wind + 0.12*fine)))*(1 - smooth(0.1, 0.4, level));
        // Whittaker gradients, with warm wet forest separated from the
        // temperate canopy and sparse tundra below the growing threshold.
        color = blend(0xb89345, 0x969d47, 0.52 + 0.54*fine);
        color = blend(color, 0x79ac4c, smooth(0.39, 0.55, moisture));
        color = blend(color, 0x236038, smooth(0.56, 0.73, moisture));
        color = blend(color, 0x07533b, smooth(17, 24, tempC)*smooth(0.67, 0.82, moisture));
        color = blend(color, 0x3b8845, valley*smooth(0.3, 0.57, moisture));
        let dune = 0;
        if (desert > 0) {
          dune = Math.sin(188*(y + 0.3*z) + 21*wind + 3*fine);
          color = blend(color, 0xa44929, desert);
          color = blend(color, 0xf7be70, desert*clamp(0.77 - 0.45*level + 0.32*wind + 0.16*dune, 0, 1));
          color = blend(color, 0xffe9ba, desert*(1 - smooth(0.06, 0.16, level)));
        }
        color = blend(color, 0x909583, 1 - smooth(-5, 5, tempC));
        color = blend(color, 0xe8d498, 1 - smooth(0, 0.033, level));
        color = blend(color, 0x804932, smooth(0.46, 0.63, level)*desert*0.68);
        color = blend(color, 0x625954, rock);
        color = blend(color, 0xadb0aa, rock*ridge);
        color = blend(color, 0xf6fbff, rock*(1 - smooth(-4, 3, tempC)));
        h = 0.16 + 0.25*level + 0.37*mountain + 0.033*fine + 0.019*dune;
        rough = 0.86;
        light += 0.1*fine + 0.09*ridge;
        if (cities) {
          const coast = 1 - smooth(0.02, 0.14, level);
          const fertile = smooth(0.26, 0.49, moisture)*(1 - smooth(0.12, 0.44, level));
          urban = Math.max(coast, fertile*0.73)*(1-ice)*(1-rock)*smooth(-9, 6, tempC);
        }
      }
      color = blend(color, 0xe0f4ff, ice);
      h = mix(h, 0.28 + 0.036*fine, ice);
      rough = mix(rough, 0.55, ice);
    }

    base[i] = (Math.min(255, (color >> 16)*light) << 16)
      | (Math.min(255, ((color >> 8) & 255)*light) << 8) | Math.min(255, (color & 255)*light);
    bump[i] = h*255;
    roughness[4*i+1] = rough*255;
    roughness[4*i+3] = glow[4*i+3] = 255;
    if (urban > 0) {
      const cluster = smooth(0.1, 0.58, noise(19*x, 19*y, 19*z) + 0.18*wind);
      const intensity = urban*cluster*smooth(0.14, 0.66, grain + 0.24*fine);
      glow[4*i] = 255*intensity;
      glow[4*i+1] = 173*intensity;
      glow[4*i+2] = 68*intensity;
    } else if (heat > 0) {
      glow[4*i] = heat*255;
      glow[4*i+1] = heat*heat*180;
      glow[4*i+2] = heat**4*60;
    }
  }, WIDTH/2);

  const pixels = albedoPixels(base, Math.floor(seededPrng(seedKey + ':grain')()*4294967296));

  function texture(bytes, width, color = false, format = THREE.RGBAFormat) {
    const map = new THREE.DataTexture(new Uint8Array(bytes.buffer), width, width/2, format);
    map.flipY = true;
    map.wrapS = THREE.RepeatWrapping;
    map.generateMipmaps = true;
    map.magFilter = THREE.LinearFilter;
    map.minFilter = THREE.LinearMipmapLinearFilter;
    if (color) map.colorSpace = THREE.SRGBColorSpace;
    map.needsUpdate = true;
    return map;
  }
  let clouds = null;
  if (cover >= 0.04) {
    sky.ctx.putImageData(sky.image, 0, 0);
    clouds = new THREE.CanvasTexture(sky.ctx.canvas);
    clouds.wrapS = THREE.RepeatWrapping;
    clouds.colorSpace = THREE.SRGBColorSpace;
  }
  return [texture(pixels, WIDTH, true), texture(bump, WIDTH/2, false, THREE.RedFormat),
    texture(roughness, WIDTH/2), texture(glow, WIDTH/2, true), clouds];
}

function ringMesh(sunDir) {
  const material = new THREE.ShaderMaterial({
    uniforms: { sunDir: { value: sunDir } },
    transparent: true, side: THREE.DoubleSide, depthWrite: false,
    vertexShader: `
      varying vec3 point;
      void main() {
        point = (modelMatrix * vec4(position, 1.)).xyz;
        gl_Position = projectionMatrix * viewMatrix * vec4(point, 1.);
      }`,
    fragmentShader: `
      uniform vec3 sunDir;
      varying vec3 point;
      void main() {
        float r = length(point);
        float t = (r - 1.32) / .76;
        float bands = .54 + .13*sin(18.*t) + .09*cos(61.*t)
          + .08*cos(163.*t) + .07*sin(397.*t);
        float gap = smoothstep(.012, .027, abs(t - .64))
                  * smoothstep(.002, .012, abs(t - .83));
        float alpha = bands * gap * smoothstep(0., .14, t) * (1. - smoothstep(.89, 1., t));
        float along = min(0., dot(point, sunDir));
        float lit = smoothstep(.92, 1.04, length(point - along*sunDir));
        vec3 color = mix(vec3(.43,.30,.21), vec3(.94,.90,.78), .5 + .34*cos(12.*t) + .16*sin(72.*t));
        gl_FragColor = vec4(color * mix(.075, 1., lit), alpha);
        #include <colorspace_fragment>
      }`,
  });
  material.forceSinglePass = true;
  const ring = new THREE.Mesh(new THREE.RingGeometry(1.32, 2.08, 96), material);
  ring.renderOrder = 4;
  return ring;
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
  let planetMesh, overlayMesh, atmosphere, accent, cloudMesh, ring;
  const sunDir = new THREE.Vector3();
  const nightOnly = { value: false };
  let ringTilt = 0, cloudOpacity = 1;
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
    const resources = new Set(maps.filter(Boolean));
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
    planetMesh = overlayMesh = atmosphere = accent = cloudMesh = ring = null;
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
    camera.zoom = ring ? Math.min(0.72, 0.445 * camera.aspect) : Math.min(1, camera.aspect);
    camera.updateProjectionMatrix();
    invalidate();
  }

  function applyOrbit() {
    // Longitude zero points along +X. Turn it toward the fixed +Z camera;
    // rotating the globe keeps the sun and star field fixed in screen space.
    planetMesh.rotation.set(orbit.pitch, orbit.yaw - Math.PI / 2, 0, 'XYZ');
    if (ring) ring.rotation.set(orbit.pitch + Math.PI/2 + 0.26 + ringTilt*0.34, -0.12 - ringTilt*0.58, 0, 'XYZ');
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

  function setPlanet({ mapSeed, planetId, planetClass, isCapital, population = 0, surface = null }) {
    if (isDisposed) return;
    const seedKey = `${mapSeed}:${planetId}:${planetClass}:${String(surface?.terrain_seed ?? '')}`;
    const cities = population >= 500 && surface?.climate !== 'barren_vacuum'
      && planetClass !== 'gas_giant' && planetClass !== 'molten';
    // SeatView sends fresh objects on monthly updates. Only the fixed
    // rendering fields (12 anchors) matter, never the changing POP count.
    const key = JSON.stringify([seedKey, cities, surface?.landform, surface?.climate,
      surface?.plate_count, surface?.sea_level_bp, surface?.mean_temp_deci_c,
      surface?.moisture_bp, surface?.cloud_cover_bp, surface?.ice_cap_bp,
      surface?.axial_tilt_deci_deg, surface?.vulcanism_bp, surface?.has_ring,
      surface?.regions?.map(r => [r.seed_lat_mrad, r.seed_lon_mrad, r.elevation_bp,
        r.temp_deci_c, r.moisture_bp, r.terrain])]);
    if (key === planetKey) return;
    try {
      const biome = biomeFor(planetClass);
      const profile = surface ?? legacySurface(biome);
      const molten = profile.landform === 'magma_crust';
      const gas = profile.landform === 'gas_bands';
      const nightLights = cities && !molten && !gas && profile.climate !== 'barren_vacuum';
      const textures = surfaceMaps(seedKey, profile, nightLights);
      for (const texture of maps) texture?.dispose();
      maps = textures;
      const material = planetMesh.material;
      [material.map, material.bumpMap, material.roughnessMap, material.emissiveMap, cloudMesh.material.map] = maps;
      nightOnly.value = nightLights;
      material.emissive.setHex(0xffffff);
      material.emissiveIntensity = molten ? 1.85 : nightLights ? 1.6 : 0;
      material.needsUpdate = true;
      cloudMesh.visible = profile.cloud_cover_bp >= 400;
      cloudOpacity = gas ? 0.32 : 0.92;
      cloudMesh.material.opacity = cloudOpacity * (overlayMesh.visible ? 0.24 : 1);
      cloudMesh.material.color.setHex(gas ? 0xffe5c1 : molten ? 0x9a766f :
        profile.climate === 'toxic_haze' ? 0xd6da82 : 0xf7fbff);
      cloudMesh.material.needsUpdate = true;
      if (ring) {
        scene.remove(ring);
        ring.geometry.dispose();
        ring.material.dispose();
        ring = null;
      }
      if (profile.has_ring === true) {
        ring = ringMesh(sunDir);
        ringTilt = profile.axial_tilt_deci_deg * Math.PI / 1800;
        scene.add(ring);
      }
      applyOrbit();
      resize();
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
    const opacity = cloudOpacity * (showOverlay ? 0.24 : 1);
    if (cloudMesh.material.opacity !== opacity) {
      cloudMesh.material.opacity = opacity;
      invalidate();
    }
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
    sunDir.copy(sun.position).normalize();
    accent = new THREE.DirectionalLight(0x85baff, 1.3);
    accent.position.set(3.8, 0.7, -4.1);
    scene.add(sun, accent, new THREE.HemisphereLight(0xd3e8ff, 0x9185a6, 0.64), starField());

    const sphere = new THREE.SphereGeometry(1, 128, 80);
    planetMesh = new THREE.Mesh(sphere, new THREE.MeshStandardMaterial({ bumpScale: 0.012 }));
    planetMesh.material.onBeforeCompile = shader => {
      shader.uniforms.nightOnly = nightOnly;
      shader.uniforms.sunDir = { value: sunDir };
      // Use the geometric normal before bump perturbation for a smooth
      // terminator. GLSL smoothstep requires increasing edges.
      shader.fragmentShader = 'uniform bool nightOnly; uniform vec3 sunDir;\n' +
        shader.fragmentShader.replace('#include <emissivemap_fragment>', `
          #include <emissivemap_fragment>
          if (nightOnly) {
            vec3 worldNormal = inverseTransformDirection(normalize(vNormal), viewMatrix);
            totalEmissiveRadiance *= 1. - smoothstep(-.22, .18, dot(worldNormal, sunDir));
          }
        `);
    };
    scene.add(planetMesh);
    cloudMesh = new THREE.Mesh(sphere, new THREE.MeshLambertMaterial({ transparent: true, depthWrite: false }));
    cloudMesh.scale.setScalar(1.015);
    cloudMesh.visible = false;
    cloudMesh.renderOrder = 2;
    overlayMesh = new THREE.Mesh(sphere, districtMaterial());
    overlayMesh.visible = false;
    overlayMesh.renderOrder = 6;
    planetMesh.add(cloudMesh, overlayMesh, crestGroup);
    atmosphere = new THREE.Mesh(sphere, atmosphereMaterial(sun));
    atmosphere.scale.setScalar(1.055);
    atmosphere.renderOrder = 3;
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
