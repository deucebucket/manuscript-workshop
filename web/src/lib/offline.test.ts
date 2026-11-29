import { describe, expect, it } from 'vitest';
import { isNetworkFailure, reduce, showable, type Load } from './offline';

describe('page load and offline states', () => {
  it('never shows an earlier page under a new title', () => {
    let st: Load = reduce({ s: 'idle' }, { e: 'request', key: 'm/1' });
    st = reduce(st, { e: 'loaded', key: 'm/1' });
    expect(showable(st, 'm/1')).toBe(true);
    st = reduce(st, { e: 'request', key: 'm/2' });
    expect(showable(st, 'm/1')).toBe(false);
    expect(showable(st, 'm/2')).toBe(false);
  });
  it('ignores late answers for pages already left', () => {
    let st: Load = reduce({ s: 'idle' }, { e: 'request', key: 'm/2' });
    st = reduce(st, { e: 'loaded', key: 'm/1' });
    expect(st).toEqual({ s: 'loading', key: 'm/2' });
    st = reduce(st, { e: 'failed', key: 'm/1', offline: true, message: '' });
    expect(st).toEqual({ s: 'loading', key: 'm/2' });
  });
  it('shows an offline card and retries when the network returns', () => {
    let st: Load = reduce({ s: 'idle' }, { e: 'request', key: 'm/3' });
    st = reduce(st, { e: 'failed', key: 'm/3', offline: true, message: 'Failed to fetch' });
    expect(st).toEqual({ s: 'offline', key: 'm/3' });
    st = reduce(st, { e: 'online' });
    expect(st).toEqual({ s: 'loading', key: 'm/3' });
    expect(reduce({ s: 'ready', key: 'x' }, { e: 'online' })).toEqual({ s: 'ready', key: 'x' });
  });
  it('keeps server errors apart from network failures', () => {
    const st = reduce({ s: 'loading', key: 'k' }, { e: 'failed', key: 'k', offline: false, message: 'not found' });
    expect(st).toEqual({ s: 'error', key: 'k', message: 'not found' });
    expect(isNetworkFailure(new TypeError('Failed to fetch'), true)).toBe(true);
    expect(isNetworkFailure({ status: 404 }, true)).toBe(false);
    expect(isNetworkFailure({ status: 503 }, true)).toBe(true);
    expect(isNetworkFailure({ status: 404 }, false)).toBe(true);
  });
});
