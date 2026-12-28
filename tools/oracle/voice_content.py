#!/usr/bin/env python3
"""Read-only voiced-content registration against captured recordings.

This measures existing PCM; it neither cooks assets nor opens an audio device.
Correlation identifies content, not a bit-exact or perceptual acceptance gate.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path
import soundfile

import numpy as np
from scipy.signal import correlate
from named_content import Snapshot


def read_channels(path):
    with soundfile.SoundFile(io.BytesIO(path) if isinstance(path, bytes) else path) as source:
        if source.subtype != "PCM_16":
            raise ValueError("expected PCM16 recording")
        pcm = source.read(dtype="int16", always_2d=True)
        return pcm.astype(np.float64), source.samplerate


def read(path):
    pcm, rate = read_channels(path)
    return pcm.mean(axis=1), rate


def passage_profile(recording, template, rate, match):
    """Inspect the entire spoken line at one alignment, including its end.

    The oracle contains music and effects too: residuals include that background.
    Independent realignment of each window would hide dropouts or timing drift.
    """
    start, gain = match["frame"], match["gain"]
    available = min(len(template), len(recording) - start)
    windows = []
    width = rate // 4
    for at in range(0, available, width):
        expected = template[at:min(at + width, available)]
        observed = recording[start + at:start + at + len(expected)]
        power = float(np.dot(expected, expected))
        if power < 16 ** 2 * len(expected):
            continue
        dot = float(np.dot(expected, observed))
        windows.append({"offset_frames": at, "frames": len(expected),
                        "source_rms_pcm16": float(np.sqrt(power / len(expected))),
                        "correlation": dot / np.sqrt(max(1., power * np.dot(observed, observed))),
                        "gain": dot / power,
                        "residual_rms_pcm16": float(np.sqrt(np.mean((observed - gain * expected) ** 2)))})
    return {"source_frames": len(template), "available_frames": available,
            "fixed_alignment": start, "fixed_prefix_gain": gain, "windows": windows,
            "minimum_correlation": min((w["correlation"] for w in windows), default=None),
            "median_correlation": float(np.median([w["correlation"] for w in windows])) if windows else None}


def locate(recording, template):
    # Search at the original sample rate. Decimating without a low-pass filter
    # can register a different passage when a short prefix contains high tones.
    a, b = recording, template
    if len(a) < len(b):
        return None
    dot = correlate(a, b, mode="valid", method="fft")
    power = np.concatenate(([0.], np.cumsum(a * a)))
    energy = power[len(b):] - power[:-len(b)]
    score = dot / np.sqrt(np.maximum(energy, 1.) * np.dot(b, b))
    peak = int(np.argmax(score))
    observed = recording[peak:peak + len(template)]
    gain = float(np.dot(observed, template) / np.dot(template, template))
    residual = observed - template * gain
    return {"frame": peak, "frames": len(template), "correlation": float(score[peak]),
            "gain": gain, "residual_rms_pcm16": float(np.sqrt(np.mean(residual * residual)))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, default=Path("local/cooked"))
    parser.add_argument("--recording", type=Path, action="append", required=True)
    voices = parser.add_mutually_exclusive_group(required=True)
    voices.add_argument("--voice", type=int, action="append")
    voices.add_argument("--all", action="store_true")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--full-profile", action="store_true",
                        help="Also measure each quarter-second of the full line at a fixed alignment")
    args = parser.parse_args()
    snapshot = Snapshot(args.assets)
    field_path = snapshot.resolve("bindings/fields.jsonc", 340, "field.jsonc")
    spec = snapshot.json(field_path)["audio"]
    bindings = snapshot.mapping("bindings/voices.jsonc")
    available = {}
    silent = {}
    for group in spec["speech"]:
        for key in group["ids"]:
            sound = snapshot.json(f"{key}/sound.jsonc")
            if sound["kind"] != "voice":
                raise ValueError("recorded voice selection requires a Voice resource")
            source = sound["source"]
            selected = snapshot.media(source) if isinstance(source, str) else source
            for original, target in bindings.items():
                if target != key:
                    continue
                voice = int(original)
                if "silence" in selected:
                    silent[voice] = selected["silence"]
                    continue
                if voice in available:
                    raise ValueError(f"duplicate recorded voice selection: {voice}")
                available[voice] = source, group.get("sample_rate") or sound.get("sample_rate")
    templates = {}
    for voice in (available if args.all else args.voice):
        if voice in silent:
            raise ValueError(f"voice {voice} is declared silence and has no identifiable audio passage")
        path, clock = available[voice]
        data = snapshot.read(path)
        pcm, rate = read(data)
        rate = clock or rate
        # Use a short prefix that remains present even when dialogue is advanced.
        count = min(len(pcm), rate * 3 // 10)
        if not np.any(pcm[:count]):
            raise ValueError("silent voice prefix")
        templates[voice] = (pcm, count, rate, hashlib.sha256(data).hexdigest())
    result = {"method": "PCM16 mono projection; normalized FFT registration at the original sample rate",
              "audio_device": False, "assets_modified": False,
              "content": {path: pin for path, (_, pin) in snapshot.files.items()},
              "media": snapshot.bindings, "declared_silence":silent, "source_inputs":snapshot.source_inputs,"recordings": []}
    for path in args.recording:
        channels, rate = read_channels(path)
        pcm = channels.mean(axis=1)
        record = {"path": str(path), "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
                  "sample_rate": rate, "frames": len(pcm), "voices": {}}
        for voice, (template, count, expected_rate, digest) in templates.items():
            if rate != expected_rate:
                raise ValueError("sample-rate mismatch; this tool does not resample")
            match = locate(pcm, template[:count])
            record["voices"][str(voice)] = {"source_sha256": digest, "match": match}
            if args.full_profile and match:
                record["voices"][str(voice)]["full_passage"] = passage_profile(pcm, template, rate, match)
                record["voices"][str(voice)]["channels"] = [
                    passage_profile(channel, template, rate, match) for channel in channels.T]
        result["recordings"].append(record)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2) + "\n")
    print(args.output)


if __name__ == "__main__":
    main()
