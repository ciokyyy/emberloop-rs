import { createUISFX, type UISFXPlayer } from 'uisfx';
import { api } from './api';
/// How often an open page tells the daemon it still shows this Session; the daemon's grace is 30 s.
const HEARTBEAT_MS = 20_000;

let player: UISFXPlayer | null = null;
let heartbeat: ReturnType<typeof setInterval> | null = null;

/** uisfx may only start an AudioContext from a trusted gesture, and a reload starts it suspended. */
export function unlockSound() {
  player ??= createUISFX({ pack: 'minimal', volume: 0.7 });
  void player.unlock().catch(() => {});
}

export function playAlert(failed: boolean) {
  unlockSound();
  player?.play(failed ? 'error' : 'success');
}

export async function registerWorker() {
  if (!navigator.serviceWorker) return;
  try {
    await navigator.serviceWorker.register('/sw.js');
  } catch {
  }
}

function keyBytes(encoded: string): Uint8Array<ArrayBuffer> {
  const raw = atob(encoded.replace(/-/g, '+').replace(/_/g, '/'));
  const bytes = new Uint8Array(new ArrayBuffer(raw.length));
  for (let at = 0; at < raw.length; at += 1) bytes[at] = raw.charCodeAt(at);
  return bytes;
}

async function enablePush(): Promise<'ok' | 'denied' | 'unsupported' | 'failed'> {
  if (!('serviceWorker' in navigator) || !('PushManager' in window)) return 'unsupported';
  void registerWorker();
  const permission = await Notification.requestPermission();
  if (permission !== 'granted') return 'denied';
  try {
    const { key } = await api.pushKey();
    const registration = await navigator.serviceWorker.ready;
    const subscription = await registration.pushManager.subscribe({
      userVisibleOnly: true,
      applicationServerKey: keyBytes(key)
    });
    const json = subscription.toJSON() as { endpoint?: string; keys?: Record<string, string> };
    await api.pushSubscribe({
      endpoint: json.endpoint ?? '',
      p256dh: json.keys?.p256dh ?? '',
      auth: json.keys?.auth ?? ''
    });
    return 'ok';
  } catch {
    return 'failed';
  }
}

export async function pushSubscribed(): Promise<boolean> {
  if (!('serviceWorker' in navigator)) return false;
  const registration = await navigator.serviceWorker.getRegistration('/');
  const subscription = await registration?.pushManager.getSubscription();
  return Boolean(subscription);
}

export async function disablePush() {
  const registration = await navigator.serviceWorker.getRegistration('/');
  const subscription = await registration?.pushManager.getSubscription();
  if (!subscription) return;
  await api.pushUnsubscribe({ endpoint: subscription.endpoint });
  await subscription.unsubscribe();
}

export async function sendTestPush(): Promise<'ok' | 'denied' | 'unsupported' | 'failed'> {
  if (!(await pushSubscribed())) {
    const enabled = await enablePush();
    if (enabled !== 'ok') return enabled;
  }
  try {
    await api.pushTest();
    return 'ok';
  } catch {
    return 'failed';
  }
}

export function reportVisible(sessionId: string | null) {
  if (heartbeat) clearInterval(heartbeat);
  heartbeat = null;
  if (!sessionId) return;
  const beat = () => {
    if (document.visibilityState !== 'visible') return;
    void api.pushVisible(sessionId).catch(() => {});
  };
  beat();
  heartbeat = setInterval(beat, HEARTBEAT_MS);
}
