import { expect, it, vi } from 'vitest'
import { Mesh, MeshBasicMaterial, OrthographicCamera, PlaneGeometry, Scene } from 'three'
import { createOfficeRenderer } from '../src/components/office/scene/office-cpu-renderer.ts'

it('renders the nearest surface without WebGL and clears its depth on the next frame', () => {
  let pixels = new Uint8ClampedArray()
  class Canvas extends EventTarget {
    getContext(kind: string) {
      expect(kind).toBe('2d')
      return {
        createImageData: (width: number, height: number) => ({ width, height, data: new Uint8ClampedArray(width * height * 4) }),
        putImageData: (image: ImageData) => { pixels = image.data.slice() },
      }
    }
  }
  vi.stubGlobal('HTMLCanvasElement', Canvas)
  try {
    const renderer = createOfficeRenderer({ canvas: new Canvas() })
    renderer.setSize(10, 10)
    const scene = new Scene()
    const camera = new OrthographicCamera(-1, 1, 1, -1, 0.1, 10)
    camera.position.z = 4
    const front = new Mesh(new PlaneGeometry(), new MeshBasicMaterial({ color: 'red' }))
    front.position.z = 1
    scene.add(front, new Mesh(new PlaneGeometry(), new MeshBasicMaterial({ color: 'blue' })))
    renderer.render(scene, camera)
    const center = 4 * 55
    expect(pixels[center]).toBeGreaterThan(0)
    expect(pixels[center + 2]).toBe(0)
    front.position.x = 2
    renderer.render(scene, camera)
    expect(pixels[center]).toBe(0)
    expect(pixels[center + 2]).toBeGreaterThan(0)
  } finally {
    vi.unstubAllGlobals()
  }
})
