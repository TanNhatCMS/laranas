import fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import {
    DEFAULT_VIEW_MODE,
    readViewMode,
    VIEW_MODE_STORAGE_KEY,
    writeViewMode,
    type ViewMode,
} from './viewPrefs';

function memoryStorage(initial: Record<string, string> = {}) {
    const data = new Map(Object.entries(initial));
    return {
        getItem: (k: string) => (data.has(k) ? (data.get(k) as string) : null),
        setItem: (k: string, v: string) => {
            data.set(k, v);
        },
    };
}

describe('viewPrefs properties', () => {
    // Feature: laranas-drive-parity, Property 71: View preference round trip
    // **Validates: Requirements 18.2**
    it('write then read returns the same mode', () => {
        fc.assert(
            fc.property(
                fc.constantFrom<ViewMode>('list', 'grid'),
                fc.constantFrom<ViewMode>('list', 'grid'),
                (first, mode) => {
                    const storage = memoryStorage();
                    writeViewMode(first, storage);
                    expect(writeViewMode(mode, storage)).toBe(true);
                    expect(readViewMode(storage)).toBe(mode);
                },
            ),
            { numRuns: 100 },
        );
    });

    // Feature: laranas-drive-parity, Property 71: View preference round trip
    it('reads the default when nothing or an invalid value is stored', () => {
        fc.assert(
            fc.property(
                fc.string().filter((s) => s !== 'list' && s !== 'grid'),
                (junk) => {
                    expect(readViewMode(memoryStorage())).toBe(DEFAULT_VIEW_MODE);
                    expect(
                        readViewMode(memoryStorage({ [VIEW_MODE_STORAGE_KEY]: junk })),
                    ).toBe(DEFAULT_VIEW_MODE);
                    expect(readViewMode(null)).toBe(DEFAULT_VIEW_MODE);
                },
            ),
            { numRuns: 100 },
        );
    });
});
