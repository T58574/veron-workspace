/**
 * Veron Audio Engine
 *
 * Generates warm, subtle Web Audio cues for terminal events.
 * Zero external audio files, zero latency.
 */
import { PREFERENCE_KEYS, readBoolean, readString, soundStatusKey, writeBoolean, writeString } from './preferences';

export type SoundStatus = 'success' | 'error' | 'prompt' | 'bell';

let audioCtx: AudioContext | null = null;

function getAudioContext(): AudioContext | null {
  try {
    if (!audioCtx) {
      const AudioContextClass =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      if (AudioContextClass) {
        audioCtx = new AudioContextClass();
      }
    }
    if (audioCtx && audioCtx.state === 'suspended') {
      audioCtx.resume();
    }
    return audioCtx;
  } catch {
    return null;
  }
}

export function isSoundEnabled(): boolean {
  return readBoolean(PREFERENCE_KEYS.soundEnabled, true);
}

export function setSoundEnabled(enabled: boolean): void {
  writeBoolean(PREFERENCE_KEYS.soundEnabled, enabled);
}

export function getSoundVolume(): number {
  const parsed = parseFloat(readString(PREFERENCE_KEYS.soundVolume, '0.55'));
  if (!isNaN(parsed) && parsed >= 0 && parsed <= 1) return parsed;
  return 0.55;
}

export function setSoundVolume(volume: number): void {
  const clamped = Math.max(0, Math.min(1, volume));
  writeString(PREFERENCE_KEYS.soundVolume, clamped.toString());
}

export function isStatusSoundEnabled(status: SoundStatus): boolean {
  return readBoolean(soundStatusKey(status), true);
}

export function setStatusSoundEnabled(status: SoundStatus, enabled: boolean): void {
  writeBoolean(soundStatusKey(status), enabled);
}

/* --- Low-level gentle tone helper ---------------------------------------- */

interface ToneSpec {
  freq: number;
  endFreq?: number;
  startOffset?: number;
  attack?: number;
  duration: number;
  gain: number;
  type?: OscillatorType;
  lowpassHz?: number;
}

function playTone(ctx: AudioContext, dest: AudioNode, spec: ToneSpec): void {
  const now = ctx.currentTime + (spec.startOffset ?? 0);
  const attack = spec.attack ?? 0.008;
  const end = now + spec.duration;

  const osc = ctx.createOscillator();
  osc.type = spec.type ?? 'sine';
  osc.frequency.setValueAtTime(spec.freq, now);
  if (spec.endFreq && spec.endFreq !== spec.freq) {
    osc.frequency.exponentialRampToValueAtTime(spec.endFreq, now + Math.min(spec.duration * 0.6, 0.12));
  }

  const env = ctx.createGain();
  env.gain.setValueAtTime(0.0001, now);
  env.gain.linearRampToValueAtTime(Math.max(0.0001, spec.gain), now + attack);
  env.gain.exponentialRampToValueAtTime(0.0001, end);

  if (spec.lowpassHz) {
    const filter = ctx.createBiquadFilter();
    filter.type = 'lowpass';
    filter.frequency.setValueAtTime(spec.lowpassHz, now);
    filter.Q.setValueAtTime(0.7, now);
    osc.connect(filter);
    filter.connect(env);
  } else {
    osc.connect(env);
  }

  env.connect(dest);
  osc.start(now);
  osc.stop(end + 0.02);
}

function playWarmCue(ctx: AudioContext, status: SoundStatus, vol: number): void {
  switch (status) {
    case 'success':
      // Warm two-step harmonic bloom (D5 -> A5 with soft D4 body)
      playTone(ctx, ctx.destination, { freq: 293.66, startOffset: 0.0, attack: 0.018, duration: 0.38, gain: vol * 0.14, lowpassHz: 1600 });
      playTone(ctx, ctx.destination, { freq: 587.33, endFreq: 659.25, startOffset: 0.0, attack: 0.014, duration: 0.24, gain: vol * 0.24, lowpassHz: 2800 });
      playTone(ctx, ctx.destination, { freq: 880.0, startOffset: 0.085, attack: 0.016, duration: 0.40, gain: vol * 0.26, lowpassHz: 3000 });
      break;
    case 'error':
      // Calm low sine cushion glide (E3 -> B2)
      playTone(ctx, ctx.destination, { freq: 174.61, endFreq: 130.81, startOffset: 0.0, attack: 0.014, duration: 0.28, gain: vol * 0.34, lowpassHz: 540 });
      playTone(ctx, ctx.destination, { freq: 261.63, endFreq: 196.0, startOffset: 0.02, attack: 0.012, duration: 0.18, gain: vol * 0.12, lowpassHz: 700 });
      break;
    case 'prompt':
      // Tactile upward bubble pop
      playTone(ctx, ctx.destination, { freq: 410.0, endFreq: 690.0, startOffset: 0.0, attack: 0.006, duration: 0.11, gain: vol * 0.28, lowpassHz: 2400 });
      playTone(ctx, ctx.destination, { freq: 1035.0, startOffset: 0.055, attack: 0.008, duration: 0.16, gain: vol * 0.14, lowpassHz: 3200 });
      break;
    case 'bell':
      // Warm marimba tap (A4 + soft octave)
      playTone(ctx, ctx.destination, { freq: 440.0, endFreq: 432.0, startOffset: 0.0, attack: 0.005, duration: 0.22, gain: vol * 0.28, lowpassHz: 2200 });
      playTone(ctx, ctx.destination, { freq: 880.0, startOffset: 0.0, attack: 0.004, duration: 0.09, gain: vol * 0.11, lowpassHz: 2800 });
      break;
  }
}

export function playStatusSound(status: SoundStatus): void {
  if (!isSoundEnabled() || !isStatusSoundEnabled(status)) return;
  const ctx = getAudioContext();
  if (!ctx) return;

  const masterVolume = getSoundVolume();
  if (masterVolume <= 0.01) return;

  playWarmCue(ctx, status, masterVolume);
}

export function testStatusSound(status: SoundStatus): void {
  const ctx = getAudioContext();
  if (!ctx) return;

  const play = () => {
    const masterVolume = Math.max(0.25, getSoundVolume());
    playWarmCue(ctx, status, masterVolume);
  };

  if (ctx.state === 'suspended') {
    ctx.resume().then(play);
  } else {
    play();
  }
}
