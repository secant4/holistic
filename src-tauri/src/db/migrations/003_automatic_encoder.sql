-- AMD's H.264 was preselected on every PC. Holistic now picks the encoder that fits the graphics card.
UPDATE settings SET value = json_set(value, '$.capture.encoder', 'auto')
WHERE key = 'app' AND json_valid(value) AND json_extract(value, '$.capture.encoder') = 'h264_amf';
