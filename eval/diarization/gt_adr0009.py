# Ground truth for the ADR-0009 diarization spike
#
# Approximate intervals supplied on June 25, 2026, recovered from the session transcript on August
# 21. Private recording (see eval/diarization/README.md), extracted with ffmpeg -ss 180 -t 600 -ac 1
# -ar 16000. The fourth speaker rarely speaks, effectively leaving three. This is approximate DER.
#
# Original absolute times
#   3:00~3:20 A / 3:20~4:00 B / 4:00~4:12 A / 4:12~4:22 B
#   4:36~5:13 C / 5:15~9:45 B / 9:50~10:45 C / 10:45~11:00 A
#   11:00~11:15 B / 11:15~11:45 A / 11:45~12:15 B / 12:20~12:45 A

# Seconds relative to the excerpt (subtract 180 s)
GT = [
    (0, 20, "A"), (20, 60, "B"), (60, 72, "A"), (72, 82, "B"),
    (96, 133, "C"), (135, 405, "B"), (410, 465, "C"), (465, 480, "A"),
    (480, 495, "B"), (495, 525, "A"), (525, 555, "B"), (560, 585, "A"),
]
FRAME = 0.1  # 100 ms resolution
