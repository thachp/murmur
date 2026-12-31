Files for turning speech into text on the phone, from [TinyASR](https://huggingface.co/TelegramMessenger/TinyASR).

- `words.pack`: `en-es-it-pt`, for English, Spanish, Italian and Portuguese (Apache 2.0, see voice-license.txt).
  Trained on YODAS (CC BY 3.0). Another pack from the same place can take its spot, such as `en-fa` for Persian.
- `speech.pack`: [Silero VAD](https://github.com/snakers4/silero-vad) (MIT), which tells speech from silence.

Both are gzip files. They have another ending because Android would unpack a `.gz`. The Android app uses these too.
