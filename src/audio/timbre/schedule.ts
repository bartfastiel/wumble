// Events wait here until the audio clock reaches them. The band plans ahead, so most of them arrive early.
import type { TimbreEvent } from './messages';

export class Schedule {
  private readonly waiting: TimbreEvent[] = [];

  add(event: TimbreEvent): void {
    // A tone taken back before it began never sounds
    if (event.type === 'off') {
      const planned = this.waiting.findIndex(({ type, id, at }) => type === 'on' && id === event.id && at >= event.at);
      if (planned >= 0) {
        this.waiting.splice(planned, 1);
        return;
      }
    }
    const later = this.waiting.findIndex(({ at }) => at > event.at);
    this.waiting.splice(later < 0 ? this.waiting.length : later, 0, event);
  }

  // Everything due before `until`, in order
  due(until: number): TimbreEvent[] {
    const rest = this.waiting.findIndex(({ at }) => at >= until);
    return this.waiting.splice(0, rest < 0 ? this.waiting.length : rest);
  }
}
