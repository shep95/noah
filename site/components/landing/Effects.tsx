'use client'

import { useEffect } from 'react'

const MOTION_STORAGE_KEY = 'noah-motion'
const PETAL_ANGLES = [-2, 2, -1, 1, 0]

type Ring = { x: number; y: number; radius: number; limit: number; alpha: number }

// Rain rings, a pointer wake and slow motes of light on the hero's water.
function paintWater(hero: HTMLElement, isStill: () => boolean) {
  const canvas = document.createElement('canvas')
  canvas.className = 'h-water'
  canvas.setAttribute('aria-hidden', 'true')
  const context = canvas.getContext('2d')
  if (!context) return () => {}
  hero.prepend(canvas)

  let width = 0
  let height = 0
  let rings: Ring[] = []
  let previous = 0
  let nextDrop = 0
  let lastWake = 0
  let visible = true
  let frame = 0

  const motes = Array.from({ length: 22 }, () => ({
    x: Math.random(),
    y: 0.35 + Math.random() * 0.6,
    size: 0.6 + Math.random() * 1.6,
    phase: Math.random() * 6.3,
  }))

  const resize = () => {
    const ratio = Math.min(window.devicePixelRatio, 2)
    width = hero.clientWidth
    height = hero.clientHeight
    canvas.width = width * ratio
    canvas.height = height * ratio
    context.setTransform(ratio, 0, 0, ratio, 0, 0)
  }
  const add = (x: number, y: number, limit: number, alpha: number) => rings.push({ x, y, radius: 2, limit, alpha })
  const move = (event: PointerEvent) => {
    const box = hero.getBoundingClientRect()
    const y = event.clientY - box.top
    if (y > height * 0.42 && event.timeStamp - lastWake > 160) {
      lastWake = event.timeStamp
      add(event.clientX - box.left, y, 55, 0.3)
    }
  }
  const press = (event: PointerEvent) => {
    const box = hero.getBoundingClientRect()
    for (const limit of [90, 140]) add(event.clientX - box.left, event.clientY - box.top, limit, 0.5)
  }

  const draw = (time: number) => {
    frame = requestAnimationFrame(draw)
    const step = Math.min(40, time - previous || 16)
    previous = time
    if (!visible) return
    context.clearRect(0, 0, width, height)
    if (isStill()) return
    if (time > nextDrop) {
      nextDrop = time + 900 + Math.random() * 1400
      add(width * (0.35 + Math.random() * 0.6), height * (0.55 + Math.random() * 0.38), 40 + Math.random() * 60, 0.28)
    }
    rings = rings.filter((ring) => ring.radius < ring.limit)
    for (const ring of rings) {
      ring.radius += step * 0.045
      context.strokeStyle = `rgba(238, 216, 198, ${Math.max(0, ring.alpha * (1 - ring.radius / ring.limit))})`
      context.beginPath()
      context.ellipse(ring.x, ring.y, ring.radius, ring.radius * 0.32, 0, 0, Math.PI * 2)
      context.stroke()
    }
    context.shadowColor = '#e8b870'
    context.shadowBlur = 9
    for (const mote of motes) {
      const x = ((mote.x + time * 0.000006 * mote.size) % 1) * width
      const y = mote.y * height + Math.sin(time * 0.0006 + mote.phase) * 14
      const alpha = 0.25 + 0.35 * Math.sin(time * 0.0014 + mote.phase * 3)
      context.fillStyle = `rgba(232, 184, 112, ${Math.max(0, alpha)})`
      context.beginPath()
      context.arc(x, y, mote.size, 0, Math.PI * 2)
      context.fill()
    }
    context.shadowBlur = 0
  }

  resize()
  const watcher = new IntersectionObserver((entries) => {
    visible = entries.some((entry) => entry.isIntersecting)
  })
  watcher.observe(hero)
  window.addEventListener('resize', resize)
  hero.addEventListener('pointermove', move)
  hero.addEventListener('pointerdown', press)
  frame = requestAnimationFrame(draw)

  return () => {
    cancelAnimationFrame(frame)
    watcher.disconnect()
    window.removeEventListener('resize', resize)
    hero.removeEventListener('pointermove', move)
    hero.removeEventListener('pointerdown', press)
    canvas.remove()
  }
}

// Everything here is decoration: without this script every page still reads.
export default function Effects() {
  useEffect(() => {
    const root = document.documentElement
    const nav = document.querySelector<HTMLElement>('.l-nav')
    const hero = document.querySelector<HTMLElement>('.h-hero')
    const stage = document.querySelector<HTMLElement>('.h-stage')
    const bloom = document.querySelector<HTMLButtonElement>('.h-bloom')
    const toggle = document.querySelector<HTMLButtonElement>('.h-motion')
    const petals = Array.from(bloom?.querySelectorAll<SVGPathElement>('path') ?? [])
    const dots = Array.from(document.querySelectorAll<HTMLButtonElement>('.h-dot'))
    const controller = new AbortController()
    const { signal } = controller

    let stored: string | null = null
    try {
      stored = window.localStorage.getItem(MOTION_STORAGE_KEY)
    } catch {
      // Private windows can refuse storage; the system setting still applies.
    }
    let still = stored ? stored === 'off' : window.matchMedia('(prefers-reduced-motion: reduce)').matches

    let frame = 0
    const update = () => {
      frame = 0
      const scrolled = window.scrollY
      const range = root.scrollHeight - window.innerHeight
      const progress = range > 0 ? scrolled / range : 0
      nav?.classList.toggle('is-scrolled', scrolled > 40)
      bloom?.classList.toggle('is-shown', scrolled > 300)
      petals.forEach((petal, index) => {
        petal.style.transform = `rotate(${(PETAL_ANGLES[index] ?? 0) * (6 + progress * 30)}deg)`
      })
      if (stage) {
        const top = stage.getBoundingClientRect().top
        const tilt = still ? 0 : Math.max(0, Math.min(1, (top - 90) / (window.innerHeight - 90)))
        stage.style.setProperty('--tilt', String(tilt))
      }
      if (hero && !still && scrolled < window.innerHeight) {
        hero.style.backgroundPositionY = `calc(100% + ${scrolled * 0.25}px)`
      }
    }
    const schedule = () => {
      if (!frame) frame = requestAnimationFrame(update)
    }

    const applyMotion = () => {
      root.classList.toggle('h-still', still)
      if (toggle) toggle.textContent = (still ? toggle.dataset.off : toggle.dataset.on) ?? ''
      update()
    }

    document.querySelectorAll('.h-more ul').forEach((list) => {
      Array.from(list.children).forEach((item, index) => {
        ;(item as HTMLElement).style.setProperty('--i', String(Math.min(index, 12)))
      })
    })

    root.classList.add('l-js')

    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) {
            entry.target.classList.add('l-visible')
            observer.unobserve(entry.target)
          }
        }
      },
      { threshold: 0.12 },
    )
    document.querySelectorAll('.l-reveal, .h-stage').forEach((element) => observer.observe(element))

    window.addEventListener('scroll', schedule, { passive: true, signal })
    window.addEventListener('resize', schedule, { signal })
    bloom?.addEventListener('click', () => window.scrollTo({ top: 0, behavior: still ? 'instant' : 'smooth' }), { signal })
    toggle?.addEventListener(
      'click',
      () => {
        still = !still
        try {
          window.localStorage.setItem(MOTION_STORAGE_KEY, still ? 'off' : 'on')
        } catch {
          // The choice then lasts for this page only.
        }
        applyMotion()
      },
      { signal },
    )
    for (const dot of dots) {
      dot.addEventListener(
        'click',
        () => {
          const open = dot.classList.contains('is-open')
          for (const other of dots) other.classList.remove('is-open')
          dot.classList.toggle('is-open', !open)
        },
        { signal },
      )
    }

    applyMotion()
    const stopWater = hero ? paintWater(hero, () => still) : undefined

    return () => {
      controller.abort()
      if (frame) cancelAnimationFrame(frame)
      observer.disconnect()
      stopWater?.()
    }
  }, [])

  return null
}
