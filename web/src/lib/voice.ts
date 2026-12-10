export const MAX_AUDIO_BYTES = 25 * 1024 * 1024;

const RECORDING_TYPES = ['audio/webm;codecs=opus', 'audio/webm', 'audio/mp4'];

export function pickAudioType(supports: (type: string) => boolean): string | undefined {
  return RECORDING_TYPES.find(supports);
}

export function insertAt(text: string, start: number, end: number, spoken: string): string {
  const before = text.slice(0, start);
  const lead = before && !/\s$/.test(before) ? ' ' : '';
  return before + lead + spoken + text.slice(end);
}
