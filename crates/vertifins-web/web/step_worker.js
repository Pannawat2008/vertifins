// Classic Web Worker for OpenCASCADE (occt-import-js) STEP tessellation.
// Served from ./web/step_worker.js, so ../vendor/ resolves to ./vendor/.
const OCCT = '../vendor/occt-import-js-0.0.23/';
importScripts(`${OCCT}occt-import-js.js`);

const kernel = occtimportjs({ locateFile: (f) => `${OCCT}${f}` });

onmessage = async (e) => {
  try {
    const occt = await kernel;
    if (e.data && e.data.warm) return;
    const r = occt.ReadStepFile(e.data.bytes, e.data.params);
    const transfer = [];
    for (const m of r.meshes ?? []) {
      m.attributes.position.array = new Float32Array(m.attributes.position.array);
      m.index.array = new Uint32Array(m.index.array);
      delete m.attributes.normal;
      delete m.brep_faces;
      transfer.push(m.attributes.position.array.buffer, m.index.array.buffer);
    }
    postMessage(r, transfer);
  } catch (err) {
    if (!e.data || !e.data.warm) {
      postMessage({ error: String(err?.message ?? err) });
    }
  }
};
