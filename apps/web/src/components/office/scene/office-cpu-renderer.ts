import { BoxGeometry, Color, Matrix4, Mesh, Vector3, type BufferGeometry, type Camera, type Scene } from 'three'

// The office camera is orthographic, so depth varies linearly across each triangle.
export function createOfficeRenderer({ canvas }: { canvas: EventTarget }) {
  if (!(canvas instanceof HTMLCanvasElement)) throw new Error('Expected an office canvas')
  const context = canvas.getContext('2d', { alpha: false })
  if (!context) throw new Error('Canvas 2D unavailable')
  const boxes = new WeakMap<BufferGeometry, BoxGeometry>()
  const projection = new Matrix4()
  const transform = new Matrix4()
  const a = new Vector3()
  const b = new Vector3()
  const c = new Vector3()
  const normal = new Vector3()
  const edge = new Vector3()
  const light = new Vector3(-0.4, 1, 0.2).normalize()
  let frame = context.createImageData(1, 1)
  let depth = new Float32Array(1)
  let vertices = new Float32Array(0)
  let ratio = 1

  function draw(mesh: Mesh) {
    const material = mesh.material
    if (Array.isArray(material) || !('color' in material) || !(material.color instanceof Color)) return
    let geometry = mesh.geometry
    // Replace bevels on furniture with the same bounding box for the CPU path.
    if (geometry.type === 'ExtrudeGeometry') {
      let box = boxes.get(geometry)
      if (!box) {
        geometry.computeBoundingBox()
        const bounds = geometry.boundingBox!
        const size = bounds.getSize(a)
        const center = bounds.getCenter(b)
        box = new BoxGeometry(size.x, size.y, size.z).translate(center.x, center.y, center.z)
        boxes.set(geometry, box)
      }
      geometry = box
    }
    const positions = geometry.getAttribute('position')
    if (!positions) return
    const { width, height, data } = frame
    transform.multiplyMatrices(projection, mesh.matrixWorld)
    if (vertices.length < positions.count * 3) vertices = new Float32Array(positions.count * 3)
    for (let i = 0; i < positions.count; i++) {
      a.fromBufferAttribute(positions, i).applyMatrix4(transform)
      vertices[i * 3] = (1 + a.x) * width / 2
      vertices[i * 3 + 1] = (1 - a.y) * height / 2
      vertices[i * 3 + 2] = a.z
    }
    const color = material.color.getHex()
    const indices = geometry.index?.array
    const count = indices?.length ?? positions.count
    for (let i = 0; i < count; i += 3) {
      const ia = indices?.[i] ?? i
      const ib = indices?.[i + 1] ?? i + 1
      const ic = indices?.[i + 2] ?? i + 2
      a.fromArray(vertices, ia * 3)
      b.fromArray(vertices, ib * 3)
      c.fromArray(vertices, ic * 3)
      const bx = b.x - a.x, by = b.y - a.y, cx = c.x - a.x, cy = c.y - a.y
      const area = bx * cy - by * cx
      if (area >= 0) continue
      const x0 = Math.max(0, Math.ceil(Math.min(a.x, b.x, c.x)))
      const x1 = Math.min(width - 1, Math.max(a.x, b.x, c.x))
      const y0 = Math.max(0, Math.ceil(Math.min(a.y, b.y, c.y)))
      const y1 = Math.min(height - 1, Math.max(a.y, b.y, c.y))
      if (x1 < x0 || y1 < y0) continue
      const ax = a.x, ay = a.y, az = a.z, bz = b.z - az, cz = c.z - az
      a.fromBufferAttribute(positions, ia).applyMatrix4(mesh.matrixWorld)
      b.fromBufferAttribute(positions, ib).applyMatrix4(mesh.matrixWorld)
      c.fromBufferAttribute(positions, ic).applyMatrix4(mesh.matrixWorld)
      normal.crossVectors(b.sub(a), edge.subVectors(c, a)).normalize()
      const shade = 0.72 + 0.31 * Math.max(0, normal.dot(light))
      const red = (color >> 16) * shade, green = ((color >> 8) & 255) * shade, blue = (color & 255) * shade
      for (let y = y0; y <= y1; y++) {
        for (let x = x0; x <= x1; x++) {
          const u = ((x - ax) * cy - (y - ay) * cx) / area
          const v = ((y - ay) * bx - (x - ax) * by) / area
          if (u < 0 || v < 0 || u + v > 1) continue
          const pixel = y * width + x
          const z = az + bz * u + cz * v
          if (z >= depth[pixel]!) continue
          depth[pixel] = z
          data[pixel * 4] = red
          data[pixel * 4 + 1] = green
          data[pixel * 4 + 2] = blue
        }
      }
    }
  }

  return {
    domElement: canvas,
    setPixelRatio(value: number) { ratio = value },
    setSize(width: number, height: number) {
      canvas.width = Math.max(1, Math.round(width * ratio))
      canvas.height = Math.max(1, Math.round(height * ratio))
      frame = context.createImageData(canvas.width, canvas.height)
      depth = new Float32Array(canvas.width * canvas.height)
    },
    render(scene: Scene, camera: Camera) {
      scene.updateMatrixWorld()
      camera.updateMatrixWorld()
      projection.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse)
      const background = scene.background instanceof Color ? scene.background.getHex() : 0xedf2f1
      const pixels = new Uint32Array(frame.data.buffer)
      pixels.fill(0xff000000 | ((background & 255) << 16) | (background & 0xff00) | (background >> 16))
      depth.fill(Infinity)
      scene.traverseVisible(object => {
        if (object instanceof Mesh) draw(object)
      })
      context.putImageData(frame, 0, 0)
    },
  }
}
