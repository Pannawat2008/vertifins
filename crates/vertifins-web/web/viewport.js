import * as THREE from '../vendor/three/three.module.js';
import { OrbitControls } from '../vendor/three/OrbitControls.js';
import './step.js';
import './orca_sync.js';

const COLOR_MODEL = 0xb8c2cc;
const COLOR_BODY = 0x14b8a6;
const COLOR_BODY_SELECTED = 0xfacc15;
const COLOR_TINE = 0xf59e0b;
const COLOR_TINE_SELECTED = 0xfef08a;
const COLOR_GHOST_OK = 0x2dd4bf;
const COLOR_GHOST_BAD = 0xef4444;

class ViewportEngine {
  constructor() {
    this.container = null;
    this.renderer = null;
    this.scene = null;
    this.camera = null;
    this.controls = null;
    this.modelMesh = null;
    this.modelBaseColor = new THREE.Color(COLOR_MODEL);
    this.finGroup = new THREE.Group();
    this.finMeshes = new Map(); // id -> { body, tine, selected }
    this.ghostGroup = new THREE.Group();
    this.ghostBody = null;
    this.ghostTine = null;
    this.plateGroup = new THREE.Group();
    this.volumeWire = null;
    this.clipRing = null;
    this.clipPlane = new THREE.Plane(new THREE.Vector3(0, 0, -1), 100);
    this.clipEnabled = false;
    this.xray = false;
    this.wallOverlay = false;
    this.bedX = 256;
    this.bedY = 256;
    this.bedZ = 256;
    this.showVolume = true;
    this.toolMode = 'select'; // 'select' | 'sway' | 'anchor' | 'lay_flat'
    this.raycaster = new THREE.Raycaster();
    this.pointer = new THREE.Vector2();
    this.pointerDownPos = null;
    this.hoverPending = null;
    this.onHoverCb = null;
    this.onClickModelCb = null;
    this.onClickFinCb = null;
    this.onClickEmptyCb = null;
    this.resizeObserver = null;
    this.rafId = null;
  }

  mount(container) {
    if (!container) return;
    if (this.container === container && this.renderer) return;
    this.dispose();
    this.container = container;

    const w = Math.max(container.clientWidth, 1);
    const h = Math.max(container.clientHeight, 1);

    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color(0x0e1116);
    this.scene.fog = new THREE.FogExp2(0x0e1116, 0.00075);

    this.camera = new THREE.PerspectiveCamera(40, w / h, 0.5, 4000);
    this.camera.up.set(0, 0, 1);
    this.camera.position.set(170, -195, 165);

    this.renderer = new THREE.WebGLRenderer({ antialias: true, powerPreference: 'high-performance' });
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    this.renderer.setSize(w, h);
    this.renderer.localClippingEnabled = true;
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = 1.08;
    container.innerHTML = '';
    container.appendChild(this.renderer.domElement);

    this.controls = new OrbitControls(this.camera, this.renderer.domElement);
    this.controls.enableDamping = true;
    this.controls.dampingFactor = 0.08;
    this.controls.maxDistance = 1600;
    this.controls.minDistance = 4;
    this.controls.target.set(0, 0, 60);
    this.controls.update();

    // Studio lighting tuned for crisp silhouette readability on dark obsidian background.
    const hemi = new THREE.HemisphereLight(0xdbeafe, 0x1e293b, 0.85);
    hemi.position.set(0, 0, 400);
    this.scene.add(hemi);

    const key = new THREE.DirectionalLight(0xffffff, 1.35);
    key.position.set(180, -200, 320);
    this.scene.add(key);

    const fill = new THREE.DirectionalLight(0x93c5fd, 0.55);
    fill.position.set(-220, 160, 140);
    this.scene.add(fill);

    const rim = new THREE.DirectionalLight(0x5eead4, 0.42);
    rim.position.set(-40, 220, 90);
    this.scene.add(rim);

    this.scene.add(this.plateGroup);
    this.scene.add(this.finGroup);
    this.scene.add(this.ghostGroup);
    this.rebuildPlate();

    // Slice plane ring indicator for Z-Layer Clipping Inspector.
    const ringGeo = new THREE.RingGeometry(0.95, 1.0, 96);
    const ringMat = new THREE.MeshBasicMaterial({
      color: 0x2dd4bf,
      transparent: true,
      opacity: 0.45,
      side: THREE.DoubleSide,
      depthWrite: false,
    });
    this.clipRing = new THREE.Mesh(ringGeo, ringMat);
    this.clipRing.visible = false;
    this.scene.add(this.clipRing);

    const dom = this.renderer.domElement;
    dom.addEventListener('pointerdown', this._onPointerDown);
    dom.addEventListener('pointermove', this._onPointerMove);
    dom.addEventListener('pointerup', this._onPointerUp);
    dom.addEventListener('pointerleave', this._onPointerLeave);

    this.resizeObserver = new ResizeObserver(() => this._onResize());
    this.resizeObserver.observe(container);

    const tick = () => {
      this.rafId = requestAnimationFrame(tick);
      if (this.hoverPending) {
        const evt = this.hoverPending;
        this.hoverPending = null;
        this._dispatchHover(evt);
      }
      this.controls.update();
      this.renderer.render(this.scene, this.camera);
    };
    tick();
  }

  dispose() {
    if (this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
    if (this.resizeObserver) {
      this.resizeObserver.disconnect();
      this.resizeObserver = null;
    }
    if (this.renderer && this.renderer.domElement) {
      const dom = this.renderer.domElement;
      dom.removeEventListener('pointerdown', this._onPointerDown);
      dom.removeEventListener('pointermove', this._onPointerMove);
      dom.removeEventListener('pointerup', this._onPointerUp);
      dom.removeEventListener('pointerleave', this._onPointerLeave);
      this.renderer.dispose();
    }
    this.renderer = null;
    this.controls = null;
    this.scene = null;
  }

  setCallbacks(onHover, onClickModel, onClickFin, onClickEmpty) {
    this.onHoverCb = onHover;
    this.onClickModelCb = onClickModel;
    this.onClickFinCb = onClickFin;
    this.onClickEmptyCb = onClickEmpty;
  }

  setToolMode(mode) {
    this.toolMode = mode;
    if (this.renderer && this.renderer.domElement) {
      this.renderer.domElement.style.cursor = mode === 'select' ? 'grab' : 'crosshair';
    }
    if (mode === 'select' || mode === 'lay_flat') {
      this.clearGhost();
    }
  }

  setBuildVolume(bx, by, bz, visible) {
    this.bedX = bx;
    this.bedY = by;
    this.bedZ = bz;
    this.showVolume = visible;
    this.rebuildPlate();
  }

  rebuildPlate() {
    if (!this.scene) return;
    while (this.plateGroup.children.length > 0) {
      const c = this.plateGroup.children.pop();
      if (c.geometry) c.geometry.dispose();
      if (c.material) c.material.dispose();
    }

    // Solid dark matte build plate slightly below z = 0 to prevent Z-fighting.
    const plateGeo = new THREE.PlaneGeometry(this.bedX, this.bedY);
    const plateMat = new THREE.MeshStandardMaterial({
      color: 0x161b24,
      roughness: 0.92,
      metalness: 0.08,
    });
    const plate = new THREE.Mesh(plateGeo, plateMat);
    plate.position.set(0, 0, -0.06);
    this.plateGroup.add(plate);

    // Build grid lines: minor (5 mm) & major (20 mm) lines matching Z-up slicer beds.
    const minorVerts = [];
    const majorVerts = [];
    const hx = this.bedX * 0.5;
    const hy = this.bedY * 0.5;
    const step = 10;
    for (let x = -Math.floor(hx / step) * step; x <= hx + 0.01; x += step) {
      const arr = Math.abs(Math.round(x) % 50) === 0 ? majorVerts : minorVerts;
      arr.push(x, -hy, -0.02, x, hy, -0.02);
    }
    for (let y = -Math.floor(hy / step) * step; y <= hy + 0.01; y += step) {
      const arr = Math.abs(Math.round(y) % 50) === 0 ? majorVerts : minorVerts;
      arr.push(-hx, y, -0.02, hx, y, -0.02);
    }
    const minorGeo = new THREE.BufferGeometry();
    minorGeo.setAttribute('position', new THREE.Float32BufferAttribute(minorVerts, 3));
    this.plateGroup.add(
      new THREE.LineSegments(minorGeo, new THREE.LineBasicMaterial({ color: 0x263040 }))
    );

    const majorGeo = new THREE.BufferGeometry();
    majorGeo.setAttribute('position', new THREE.Float32BufferAttribute(majorVerts, 3));
    this.plateGroup.add(
      new THREE.LineSegments(majorGeo, new THREE.LineBasicMaterial({ color: 0x3b4a62 }))
    );

    // Crisp outer plate border.
    const borderGeo = new THREE.EdgesGeometry(new THREE.BoxGeometry(this.bedX, this.bedY, 0.04));
    const border = new THREE.LineSegments(
      borderGeo,
      new THREE.LineBasicMaterial({ color: 0x526580 })
    );
    border.position.set(0, 0, -0.02);
    this.plateGroup.add(border);

    // Z-up axis triad at front-left bed corner.
    const ox = -hx + 4;
    const oy = -hy + 4;
    const axisLen = 28;
    const addAxis = (dx, dy, dz, color) => {
      const g = new THREE.BufferGeometry().setFromPoints([
        new THREE.Vector3(ox, oy, 0.2),
        new THREE.Vector3(ox + dx, oy + dy, 0.2 + dz),
      ]);
      this.plateGroup.add(new THREE.Line(g, new THREE.LineBasicMaterial({ color })));
    };
    addAxis(axisLen, 0, 0, 0xef4444); // X
    addAxis(0, axisLen, 0, 0x22c55e); // Y
    addAxis(0, 0, axisLen, 0x3b82f6); // Z

    // Optional translucent build-volume wireframe box.
    if (this.showVolume) {
      const boxGeo = new THREE.EdgesGeometry(new THREE.BoxGeometry(this.bedX, this.bedY, this.bedZ));
      this.volumeWire = new THREE.LineSegments(
        boxGeo,
        new THREE.LineBasicMaterial({ color: 0x334155, transparent: true, opacity: 0.45 })
      );
      this.volumeWire.position.set(0, 0, this.bedZ * 0.5);
      this.plateGroup.add(this.volumeWire);
    }

    if (this.clipRing) {
      this.clipRing.scale.set(Math.max(hx, hy) * 1.1, Math.max(hx, hy) * 1.1, 1);
    }
  }

  _activeClipPlanes() {
    return this.clipEnabled ? [this.clipPlane] : [];
  }

  _applyClipPlanesToScene() {
    const planes = this._activeClipPlanes();
    if (this.modelMesh && this.modelMesh.material) {
      this.modelMesh.material.clippingPlanes = planes;
      this.modelMesh.material.needsUpdate = true;
    }
    for (const entry of this.finMeshes.values()) {
      if (entry.body) {
        entry.body.material.clippingPlanes = planes;
        entry.body.material.needsUpdate = true;
      }
      if (entry.tine) {
        entry.tine.material.clippingPlanes = planes;
        entry.tine.material.needsUpdate = true;
      }
    }
  }

  setModelMesh(positions, wallColors, useWallOverlay, shouldFit = false) {
    if (!this.scene) return;
    if (this.modelMesh) {
      this.scene.remove(this.modelMesh);
      this.modelMesh.geometry.dispose();
      this.modelMesh.material.dispose();
      this.modelMesh = null;
    }
    if (!positions || positions.length === 0) return;

    const geo = new THREE.BufferGeometry();
    geo.setAttribute('position', new THREE.BufferAttribute(new Float32Array(positions), 3));
    if (wallColors && wallColors.length === positions.length) {
      geo.setAttribute('color', new THREE.BufferAttribute(new Float32Array(wallColors), 3));
    }
    geo.computeVertexNormals();
    geo.computeBoundingBox();

    this.wallOverlay = !!useWallOverlay;
    const mat = this._makeModelMaterial();
    this.modelMesh = new THREE.Mesh(geo, mat);
    this.modelMesh.userData.kind = 'model';
    this.scene.add(this.modelMesh);

    if (shouldFit) {
      this.fitCamera();
    }
  }

  _makeModelMaterial() {
    return new THREE.MeshStandardMaterial({
      color: this.wallOverlay ? 0xffffff : COLOR_MODEL,
      vertexColors: this.wallOverlay,
      roughness: 0.62,
      metalness: 0.14,
      transparent: this.xray,
      opacity: this.xray ? 0.35 : 1.0,
      depthWrite: !this.xray,
      side: THREE.DoubleSide,
      clippingPlanes: this._activeClipPlanes(),
    });
  }

  setWallOverlay(enabled) {
    this.wallOverlay = !!enabled;
    if (this.modelMesh) {
      this.modelMesh.material.dispose();
      this.modelMesh.material = this._makeModelMaterial();
    }
  }

  setXray(enabled) {
    this.xray = !!enabled;
    if (this.modelMesh) {
      this.modelMesh.material.dispose();
      this.modelMesh.material = this._makeModelMaterial();
    }
  }

  clearFins() {
    for (const entry of this.finMeshes.values()) {
      if (entry.body) {
        this.finGroup.remove(entry.body);
        entry.body.geometry.dispose();
        entry.body.material.dispose();
      }
      if (entry.tine) {
        this.finGroup.remove(entry.tine);
        entry.tine.geometry.dispose();
        entry.tine.material.dispose();
      }
    }
    this.finMeshes.clear();
  }

  addOrUpdateFin(id, bodyPos, tinePos, selected) {
    if (!this.scene) return;
    const prev = this.finMeshes.get(id);
    if (prev) {
      if (prev.body) {
        this.finGroup.remove(prev.body);
        prev.body.geometry.dispose();
        prev.body.material.dispose();
      }
      if (prev.tine) {
        this.finGroup.remove(prev.tine);
        prev.tine.geometry.dispose();
        prev.tine.material.dispose();
      }
      this.finMeshes.delete(id);
    }

    const planes = this._activeClipPlanes();
    let body = null;
    if (bodyPos && bodyPos.length > 0) {
      const geo = new THREE.BufferGeometry();
      geo.setAttribute('position', new THREE.BufferAttribute(new Float32Array(bodyPos), 3));
      geo.computeVertexNormals();
      const mat = new THREE.MeshStandardMaterial({
        color: selected ? COLOR_BODY_SELECTED : COLOR_BODY,
        roughness: 0.48,
        metalness: 0.16,
        emissive: selected ? 0x422006 : 0x042f2e,
        emissiveIntensity: selected ? 0.35 : 0.15,
        side: THREE.DoubleSide,
        clippingPlanes: planes,
      });
      body = new THREE.Mesh(geo, mat);
      body.userData = { kind: 'fin', finId: id };
      this.finGroup.add(body);
    }

    let tine = null;
    if (tinePos && tinePos.length > 0) {
      const geo = new THREE.BufferGeometry();
      geo.setAttribute('position', new THREE.BufferAttribute(new Float32Array(tinePos), 3));
      geo.computeVertexNormals();
      const mat = new THREE.MeshStandardMaterial({
        color: selected ? COLOR_TINE_SELECTED : COLOR_TINE,
        roughness: 0.4,
        metalness: 0.08,
        emissive: selected ? 0x713f12 : 0x451a03,
        emissiveIntensity: 0.32,
        side: THREE.DoubleSide,
        clippingPlanes: planes,
      });
      tine = new THREE.Mesh(geo, mat);
      tine.userData = { kind: 'fin', finId: id };
      this.finGroup.add(tine);
    }

    this.finMeshes.set(id, { body, tine, selected: !!selected });
  }

  setGhost(bodyPos, tinePos, valid) {
    this.clearGhost();
    if (!this.scene) return;
    if ((!bodyPos || bodyPos.length === 0) && (!tinePos || tinePos.length === 0)) return;
    const color = valid ? COLOR_GHOST_OK : COLOR_GHOST_BAD;
    if (bodyPos && bodyPos.length > 0) {
      const geo = new THREE.BufferGeometry();
      geo.setAttribute('position', new THREE.BufferAttribute(new Float32Array(bodyPos), 3));
      geo.computeVertexNormals();
      const mat = new THREE.MeshBasicMaterial({
        color,
        transparent: true,
        opacity: valid ? 0.48 : 0.55,
        depthWrite: false,
        side: THREE.DoubleSide,
      });
      this.ghostBody = new THREE.Mesh(geo, mat);
      this.ghostGroup.add(this.ghostBody);
    }
    if (tinePos && tinePos.length > 0) {
      const geo = new THREE.BufferGeometry();
      geo.setAttribute('position', new THREE.BufferAttribute(new Float32Array(tinePos), 3));
      geo.computeVertexNormals();
      const mat = new THREE.MeshBasicMaterial({
        color: valid ? COLOR_TINE : COLOR_GHOST_BAD,
        transparent: true,
        opacity: 0.78,
        depthWrite: false,
        side: THREE.DoubleSide,
      });
      this.ghostTine = new THREE.Mesh(geo, mat);
      this.ghostGroup.add(this.ghostTine);
    }
  }

  clearGhost() {
    if (this.ghostBody) {
      this.ghostGroup.remove(this.ghostBody);
      this.ghostBody.geometry.dispose();
      this.ghostBody.material.dispose();
      this.ghostBody = null;
    }
    if (this.ghostTine) {
      this.ghostGroup.remove(this.ghostTine);
      this.ghostTine.geometry.dispose();
      this.ghostTine.material.dispose();
      this.ghostTine = null;
    }
  }

  setClipPlane(enabled, zMm) {
    this.clipEnabled = !!enabled;
    this.clipPlane.constant = zMm;
    this._applyClipPlanesToScene();
    if (this.clipRing) {
      this.clipRing.visible = this.clipEnabled;
      this.clipRing.position.set(0, 0, zMm);
    }
  }

  fitCamera() {
    if (!this.modelMesh || !this.camera || !this.controls) return;
    this.modelMesh.geometry.computeBoundingBox();
    const box = this.modelMesh.geometry.boundingBox;
    if (!box || box.isEmpty()) return;
    const center = new THREE.Vector3();
    const size = new THREE.Vector3();
    box.getCenter(center);
    box.getSize(size);
    const maxDim = Math.max(size.x, size.y, size.z, 40);
    const dist = maxDim * 1.85;
    this.controls.target.copy(center);
    this.camera.position.set(
      center.x + dist * 0.72,
      center.y - dist * 0.85,
      Math.max(center.z + dist * 0.48, 35)
    );
    this.controls.update();
  }

  focusZ(zMm) {
    if (!this.camera || !this.controls) return;
    const tgt = this.controls.target.clone();
    const offset = this.camera.position.clone().sub(tgt).normalize().multiplyScalar(32);
    const newTgt = new THREE.Vector3(0, 0, zMm);
    this.controls.target.copy(newTgt);
    this.camera.position.set(newTgt.x + offset.x, newTgt.y + offset.y, zMm + 16);
    this.controls.update();
  }

  _onResize() {
    if (!this.container || !this.renderer || !this.camera) return;
    const w = Math.max(this.container.clientWidth, 1);
    const h = Math.max(this.container.clientHeight, 1);
    this.camera.aspect = w / h;
    this.camera.updateProjectionMatrix();
    this.renderer.setSize(w, h);
  }

  _updatePointer(e) {
    const rect = this.renderer.domElement.getBoundingClientRect();
    this.pointer.x = ((e.clientX - rect.left) / rect.width) * 2 - 1;
    this.pointer.y = -((e.clientY - rect.top) / rect.height) * 2 + 1;
  }

  _onPointerDown = (e) => {
    if (e.button !== 0) return;
    this.pointerDownPos = { x: e.clientX, y: e.clientY };
  };

  _onPointerMove = (e) => {
    if (!this.modelMesh) return;
    if (this.toolMode === 'sway' || this.toolMode === 'anchor') {
      this.hoverPending = e;
    }
  };

  _onPointerLeave = () => {
    this.hoverPending = null;
    this.clearGhost();
  };

  _dispatchHover(e) {
    if (!this.modelMesh || !this.onHoverCb) return;
    this._updatePointer(e);
    this.raycaster.setFromCamera(this.pointer, this.camera);
    const hits = this.raycaster.intersectObject(this.modelMesh, false);
    if (hits.length > 0) {
      const h = hits[0];
      const fi = h.faceIndex ?? 0;
      const p = h.point;
      this.onHoverCb(fi, p.x, p.y, p.z);
    } else {
      this.clearGhost();
    }
  }

  _onPointerUp = (e) => {
    if (e.button !== 0 || !this.pointerDownPos) return;
    const dx = e.clientX - this.pointerDownPos.x;
    const dy = e.clientY - this.pointerDownPos.y;
    this.pointerDownPos = null;
    if (Math.hypot(dx, dy) > 4) return; // Was an orbit drag.

    this._updatePointer(e);
    this.raycaster.setFromCamera(this.pointer, this.camera);

    if (this.toolMode === 'select') {
      const finTargets = [];
      for (const entry of this.finMeshes.values()) {
        if (entry.body) finTargets.push(entry.body);
        if (entry.tine) finTargets.push(entry.tine);
      }
      const finHits = this.raycaster.intersectObjects(finTargets, false);
      if (finHits.length > 0 && this.onClickFinCb) {
        const fid = finHits[0].object.userData.finId;
        this.onClickFinCb(fid);
        return;
      }
      if (this.onClickEmptyCb) this.onClickEmptyCb();
      return;
    }

    if (this.modelMesh && this.onClickModelCb) {
      const hits = this.raycaster.intersectObject(this.modelMesh, false);
      if (hits.length > 0) {
        const h = hits[0];
        this.onClickModelCb(h.faceIndex ?? 0, h.point.x, h.point.y, h.point.z);
      }
    }
  };
}

window.VertiFinsViewport = new ViewportEngine();
window.dispatchEvent(new Event('vertifins-viewport-ready'));
