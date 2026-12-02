import { fade, slide as slideHeight, type TransitionConfig } from 'svelte/transition';

export { flip } from 'svelte/animate';

type Step = 'instant' | 'standard' | 'emphasis';
type SlideOptions = { axis?: 'x' | 'y'; amount?: number; step?: Step; delay?: number; skip?: boolean };

const DURATION_TOKENS: Record<Step, string> = {
  instant: '--dur-instant',
  standard: '--dur-standard',
  emphasis: '--dur-emphasis'
};

const bezier = (p1: number, p2: number, t: number) => {
  const u = 1 - t;
  return 3 * u * u * t * p1 + 3 * u * t * t * p2 + t * t * t;
};

function cubicBezier(value: string): (t: number) => number {
  const numbers = value.match(/-?\d*\.?\d+/g)?.map(Number) ?? [];
  if (numbers.length !== 4) return (t) => t;
  const [x1, y1, x2, y2] = numbers;
  return (t) => {
    if (t <= 0 || t >= 1) return t;
    let low = 0;
    let high = 1;
    for (let i = 0; i < 16; i += 1) {
      const mid = (low + high) / 2;
      if (bezier(x1, x2, mid) < t) low = mid;
      else high = mid;
    }
    return bezier(y1, y2, (low + high) / 2);
  };
}

function prefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return false;
  return Boolean(window.matchMedia('(prefers-reduced-motion: reduce)').matches);
}

const token = (name: string) =>
  typeof document === 'undefined' ? '' : getComputedStyle(document.documentElement).getPropertyValue(name);

function durationMs(value: string) {
  const n = Number.parseFloat(value);
  if (!Number.isFinite(n)) return 0;
  const unit = value.trim();
  return unit.endsWith('ms') ? n : unit.endsWith('s') ? n * 1000 : n;
}

export function motionParams(step: Step = 'standard') {
  const ms = durationMs(token(DURATION_TOKENS[step]));
  const duration = prefersReducedMotion() || !(ms > 0) ? 0 : ms;
  return { duration, easing: cubicBezier(token('--ease-smooth')) };
}

export function slide(_node: Element | null, options: SlideOptions = {}): TransitionConfig {
  const { axis = 'y', amount = 8, step = 'emphasis', delay = 0 } = options;
  const { duration, easing } = motionParams(step);
  return {
    duration,
    delay,
    easing,
    css: (t) => {
      const travel = (1 - t) * amount;
      return `opacity: ${t}; transform: ${axis === 'x' ? `translateX(${travel}px)` : `translateY(${travel}px)`};`;
    }
  };
}

const travel = (node: Element | null, { skip = false, ...options }: SlideOptions = {}) =>
  skip ? ({ duration: 0 } as TransitionConfig) : slide(node, options);

export const rise = (node: Element | null, options?: SlideOptions) => travel(node, { amount: 8, ...options });
export const slideUp = (node: Element | null, options?: SlideOptions) => travel(node, { amount: 10, ...options });
export const slideDown = (node: Element | null, options?: SlideOptions) => travel(node, { amount: -8, ...options });

export function fadeAt(node: Element, options?: { step?: Step; skip?: boolean }): TransitionConfig {
  if (options?.skip) return { duration: 0 };
  return fade(node, motionParams(options?.step ?? 'standard'));
}

export function collapse(node: Element, options?: { step?: Step }) {
  return slideHeight(node, motionParams(options?.step ?? 'standard'));
}

export function flipAnimation() {
  const { duration, easing } = motionParams('standard');
  return duration ? { duration, easing } : { duration: 0 };
}

export const rowEnter: SlideOptions = { amount: 8, step: 'standard' };

export function flipReady(node: Element) {
  if (typeof node.getAnimations !== 'function') node.getAnimations = () => [];
}
