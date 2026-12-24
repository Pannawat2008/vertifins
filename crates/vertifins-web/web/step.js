// Lazy-loaded STEP (ISO-10303-21) tessellation bridge backed by OpenCASCADE WASM.
// The ~7.3 MB OCCT kernel is only fetched when the user clicks Import or drags a file.
const STEP_PARAMS = {
  linearUnit: 'millimeter',
  linearDeflectionType: 'absolute_value',
  linearDeflection: 0.01,
  angularDeflection: 0.1,
};

function subtreeMeshes(node, out = []) {
  for (const idx of node.meshes ?? []) out.push(idx);
  for (const child of node.children ?? []) subtreeMeshes(child, out);
  return out;
}

function computeSize(positions) {
  let minX = Infinity, minY = Infinity, minZ = Infinity;
  let maxX = -Infinity, maxY = -Infinity, maxZ = -Infinity;
  for (let i = 0; i < positions.length; i += 3) {
    const x = positions[i];
    const y = positions[i + 1];
    const z = positions[i + 2];
    if (x < minX) minX = x;
    if (x > maxX) maxX = x;
    if (y < minY) minY = y;
    if (y > maxY) maxY = y;
    if (z < minZ) minZ = z;
    if (z > maxZ) maxZ = z;
  }
  if (!Number.isFinite(minX)) return [0, 0, 0];
  return [maxX - minX, maxY - minY, maxZ - minZ];
}

function stepObjects(result) {
  if (!result || !result.success) {
    throw new Error('The CAD kernel could not read this STEP file');
  }
  const meshes = result.meshes ?? [];
  let node = result.root ?? { name: '', meshes: meshes.map((_, i) => i), children: [] };
  while ((!node.meshes || node.meshes.length === 0) && node.children && node.children.length === 1) {
    node = node.children[0];
  }
  const groups = (node.meshes && node.meshes.length > 0) || !node.children || node.children.length === 0
    ? [node]
    : node.children;

  const objects = [];
  for (const g of groups) {
    const ids = subtreeMeshes(g);
    let tris = 0;
    for (const id of ids) {
      const m = meshes[id];
      if (m && m.index && m.index.array) {
        tris += Math.floor(m.index.array.length / 3);
      }
    }
    if (!tris) continue;

    const positions = new Float32Array(tris * 9);
    let o = 0;
    for (const id of ids) {
      const m = meshes[id];
      if (!m || !m.attributes?.position?.array || !m.index?.array) continue;
      const p = m.attributes.position.array;
      const idx = m.index.array;
      for (let t = 0; t < idx.length; t++) {
        const v = idx[t] * 3;
        positions[o++] = p[v];
        positions[o++] = p[v + 1];
        positions[o++] = p[v + 2];
      }
    }
    const name = g.name || meshes[ids[0]]?.name || `Body ${objects.length + 1}`;
    objects.push({
      name,
      positions,
      tris,
      size: computeSize(positions),
    });
  }
  if (objects.length === 0) {
    throw new Error('This STEP file contains no solid geometry');
  }
  return objects;
}

let worker = null;
let workerDisabled = false;
let mainKernelPromise = null;
const OCCT_BASE = new URL('../vendor/occt-import-js-0.0.23/', import.meta.url).href;

function ensureWorker() {
  if (!worker) {
    worker = new Worker(new URL('./step_worker.js', import.meta.url));
  }
  return worker;
}

function warmStep() {
  if (workerDisabled || worker) return;
  try {
    ensureWorker().postMessage({ warm: true });
  } catch (err) {
    console.warn('STEP worker warm failed:', err);
    workerDisabled = true;
  }
}

function loadMainKernel() {
  if (mainKernelPromise) return mainKernelPromise;
  mainKernelPromise = new Promise((resolve, reject) => {
    const init = () => {
      try {
        if (typeof globalThis.occtimportjs !== 'function') {
          reject(new Error('occtimportjs global not found after script load'));
          return;
        }
        globalThis
          .occtimportjs({ locateFile: (f) => `${OCCT_BASE}${f}` })
          .then(resolve, reject);
      } catch (err) {
        reject(err);
      }
    };
    if (typeof globalThis.occtimportjs === 'function') {
      init();
      return;
    }
    const script = document.createElement('script');
    script.src = `${OCCT_BASE}occt-import-js.js`;
    script.async = true;
    script.onload = init;
    script.onerror = () => reject(new Error(`Failed to fetch ${script.src}`));
    document.head.appendChild(script);
  });
  mainKernelPromise.catch(() => {
    mainKernelPromise = null;
  });
  return mainKernelPromise;
}

async function readStepInWorker(bytes) {
  const w = ensureWorker();
  const data = new Uint8Array(bytes);
  return new Promise((resolve, reject) => {
    const fail = (msg) => {
      w.terminate();
      if (worker === w) worker = null;
      reject(new Error(msg));
    };
    w.onmessage = (e) => {
      if (e.data && e.data.error) {
        fail(e.data.error);
      } else {
        resolve(e.data);
      }
    };
    w.onerror = (e) => fail(e.message || 'STEP worker failed to load');
    w.postMessage({ bytes: data, params: STEP_PARAMS }, [data.buffer]);
  });
}

async function readStepMainThread(bytes) {
  const occt = await loadMainKernel();
  return occt.ReadStepFile(new Uint8Array(bytes), STEP_PARAMS);
}

async function readStep(bytes) {
  let result;
  if (!workerDisabled) {
    try {
      result = await readStepInWorker(bytes);
    } catch (err) {
      console.warn('STEP worker unavailable, retrying on main thread:', err);
      workerDisabled = true;
      result = await readStepMainThread(bytes);
    }
  } else {
    result = await readStepMainThread(bytes);
  }
  return stepObjects(result);
}

window.VertiFinsStep = {
  warmStep,
  readStepCallback(bytesUint8, onOk, onErr) {
    readStep(bytesUint8)
      .then((objs) => onOk(objs))
      .catch((err) => onErr(String(err?.message ?? err)));
  },
};
