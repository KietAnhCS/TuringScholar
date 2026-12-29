/** Nhận ra lúc người dùng đã nói xong, để không phải bấm nút dừng. */
export class SilenceDetector {
  private floor = Infinity
  private spokenMs = 0
  private quietMs = 0
  private last: number | null = null

  constructor(
    private readonly quietLimitMs = 1100,
    private readonly minSpeechMs = 250
  ) {}

  /** @returns true khi đã có tiếng nói rồi im đủ lâu. */
  push(level: number, now: number): boolean {
    const elapsed = this.last === null ? 0 : now - this.last
    this.last = now
    // Nền ồn bám theo mức thấp nhất, nhích lên rất chậm để theo kịp phòng ồn dần.
    this.floor = Math.min(level, this.floor === Infinity ? level : this.floor * 1.002)
    if (level > Math.max(0.012, this.floor * 3)) {
      this.spokenMs += elapsed
      this.quietMs = 0
    } else {
      this.quietMs += elapsed
    }
    return this.spokenMs >= this.minSpeechMs && this.quietMs >= this.quietLimitMs
  }
}
