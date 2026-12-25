// VertiFins Web Studio <-> OrcaSlicer local loopback live sync bridge client.
(() => {
  const DEFAULT_URL = 'http://127.0.0.1:47123';
  const B64_CHUNK = 0x8000;

  let debounceTimer = null;
  let pollTimer = null;
  let pollInFlight = false;

  function makeTimeout(ms) {
    const controller = new AbortController();
    const id = window.setTimeout(() => controller.abort(), ms);
    return {
      signal: controller.signal,
      cleanup: () => window.clearTimeout(id),
    };
  }

  function bytesToBase64(uint8) {
    if (!uint8 || uint8.byteLength === 0) return '';
    const chunks = [];
    for (let i = 0; i < uint8.byteLength; i += B64_CHUNK) {
      const slice = uint8.subarray(i, Math.min(i + B64_CHUNK, uint8.byteLength));
      chunks.push(String.fromCharCode.apply(null, slice));
    }
    return window.btoa(chunks.join(''));
  }

  function safeDecodeHeader(raw) {
    if (!raw) return 'orca_plate_model';
    try {
      return decodeURIComponent(raw);
    } catch (_) {
      return raw;
    }
  }

  function normalizeUrl(baseUrl) {
    return String(baseUrl || DEFAULT_URL).trim().replace(/\/+$/, '');
  }

  async function checkStatus(baseUrl, onResult) {
    const url = `${normalizeUrl(baseUrl)}/status`;
    const timeout = makeTimeout(1500);
    try {
      const resp = await window.fetch(url, {
        method: 'GET',
        mode: 'cors',
        cache: 'no-store',
        signal: timeout.signal,
      });
      if (!resp.ok) {
        if (typeof onResult === 'function') onResult('');
        return null;
      }
      const text = await resp.text();
      if (typeof onResult === 'function') onResult(text);
      try {
        return JSON.parse(text);
      } catch (_) {
        return null;
      }
    } catch (_) {
      if (typeof onResult === 'function') onResult('');
      return null;
    } finally {
      timeout.cleanup();
    }
  }

  async function pushSync(baseUrl, metaJson, finTrisF32, threemfBytes, finsStlBytes, onOk, onErr) {
    const url = `${normalizeUrl(baseUrl)}/sync`;
    let payload;
    try {
      payload = JSON.parse(metaJson || '{}');
    } catch (err) {
      if (typeof onErr === 'function') onErr(`Invalid sync metadata: ${err}`);
      return;
    }

    if (finTrisF32 && finTrisF32.byteLength > 0) {
      const finView = new Uint8Array(
        finTrisF32.buffer,
        finTrisF32.byteOffset,
        finTrisF32.byteLength
      );
      payload.fin_tris_b64 = bytesToBase64(finView);
    } else {
      payload.fin_tris_b64 = '';
    }

    if (threemfBytes && threemfBytes.byteLength > 0) {
      payload.threemf_b64 = bytesToBase64(threemfBytes);
    }
    if (finsStlBytes && finsStlBytes.byteLength > 0) {
      payload.fins_stl_b64 = bytesToBase64(finsStlBytes);
    }

    const timeout = makeTimeout(8000);
    try {
      const resp = await window.fetch(url, {
        method: 'POST',
        mode: 'cors',
        cache: 'no-store',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload),
        signal: timeout.signal,
      });
      const text = await resp.text();
      let data = null;
      try {
        data = JSON.parse(text);
      } catch (_) {
        data = null;
      }
      if (!resp.ok || (data && data.ok === false)) {
        const msg = (data && data.error) || `HTTP ${resp.status}`;
        if (typeof onErr === 'function') onErr(msg);
        return;
      }
      if (typeof onOk === 'function') onOk(text);
    } catch (err) {
      const msg = err && err.name === 'AbortError'
        ? 'OrcaSlicer bridge timed out'
        : `Could not reach OrcaSlicer Live Bridge (${err})`;
      if (typeof onErr === 'function') onErr(msg);
    } finally {
      timeout.cleanup();
    }
  }

  async function pullPlateModel(baseUrl, onOk, onErr) {
    const url = `${normalizeUrl(baseUrl)}/plate-model`;
    const timeout = makeTimeout(5000);
    try {
      const resp = await window.fetch(url, {
        method: 'GET',
        mode: 'cors',
        cache: 'no-store',
        signal: timeout.signal,
      });
      if (!resp.ok) {
        let msg = `HTTP ${resp.status}`;
        try {
          const data = await resp.json();
          if (data && data.error) msg = data.error;
        } catch (_) {
          // ignore parse errors
        }
        if (typeof onErr === 'function') onErr(msg);
        return;
      }
      const rawName = resp.headers.get('X-VertiFins-Model-Name') || 'orca_plate_model';
      const sizeStr = resp.headers.get('X-VertiFins-Model-Size') || '';
      const decoded = safeDecodeHeader(rawName);
      const filename = decoded.toLowerCase().endsWith('.stl') ? decoded : `${decoded}.stl`;
      const buf = await resp.arrayBuffer();
      const bytes = new Uint8Array(buf);
      if (typeof onOk === 'function') onOk(filename, bytes, sizeStr);
    } catch (err) {
      const msg = err && err.name === 'AbortError'
        ? 'Timed out pulling plate model'
        : `Could not reach OrcaSlicer Live Bridge (${err})`;
      if (typeof onErr === 'function') onErr(msg);
    } finally {
      timeout.cleanup();
    }
  }

  function scheduleDebounce(delayMs, fn) {
    if (debounceTimer !== null) {
      window.clearTimeout(debounceTimer);
    }
    debounceTimer = window.setTimeout(() => {
      debounceTimer = null;
      if (typeof fn === 'function') fn();
    }, Math.max(50, Number(delayMs) || 300));
  }

  function cancelDebounce() {
    if (debounceTimer !== null) {
      window.clearTimeout(debounceTimer);
      debounceTimer = null;
    }
  }

  function stopPolling() {
    if (pollTimer !== null) {
      window.clearInterval(pollTimer);
      pollTimer = null;
    }
    pollInFlight = false;
  }

  function startPolling(baseUrl, intervalMs, onStatus) {
    stopPolling();
    const run = async () => {
      if (pollInFlight || document.hidden) return;
      pollInFlight = true;
      try {
        await checkStatus(baseUrl, onStatus);
      } finally {
        pollInFlight = false;
      }
    };
    run();
    pollTimer = window.setInterval(run, Math.max(1000, Number(intervalMs) || 3500));
  }

  window.VertiFinsOrcaSync = {
    DEFAULT_URL,
    checkStatus,
    pushSync,
    pullPlateModel,
    scheduleDebounce,
    cancelDebounce,
    startPolling,
    stopPolling,
  };
})();
