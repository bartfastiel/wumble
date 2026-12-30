import { describe, expect, it } from 'vitest';
import type { TimbreEvent } from './messages';
import { Schedule } from './schedule';

const on = (id: number, at: number): TimbreEvent => ({ type: 'on', at, id, part: 0, hz: 440, gain: 1, tone: 0 });
const off = (id: number, at: number): TimbreEvent => ({ type: 'off', at, id });

describe('Schedule', () => {
  it('hands events out in order of time, and those of one moment in order of arrival', () => {
    const schedule = new Schedule();
    const events = [on(1, 2), on(2, 1), off(2, 2), on(3, 3)] as const;
    for (const event of events) schedule.add(event);
    expect(schedule.due(1)).toEqual([]);
    expect(schedule.due(2.5)).toEqual([events[1], events[0], events[2]]);
    expect(schedule.due(9)).toEqual([events[3]]);
    expect(schedule.due(9)).toEqual([]);
  });

  it('forgets a tone taken back before it began, and only that one', () => {
    const schedule = new Schedule();
    schedule.add(on(1, 5));
    schedule.add(on(2, 5));
    schedule.add(off(1, 4));
    expect(schedule.due(9)).toEqual([on(2, 5)]);
  });

  it('keeps the end of a tone that has begun', () => {
    const schedule = new Schedule();
    schedule.add(on(1, 1));
    schedule.due(2);
    schedule.add(off(1, 3));
    expect(schedule.due(4)).toEqual([off(1, 3)]);
  });
});
