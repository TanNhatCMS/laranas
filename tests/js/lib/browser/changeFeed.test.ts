// @vitest-environment node
import { describe, expect, it, vi } from 'vite-plus/test';
import { followChanges, touchesFolder, type Change } from '@/lib/browser/changeFeed';

function change(partial: Partial<Change>): Change {
    return {
        id: 1,
        folder_id: 10,
        previous_folder_id: null,
        parent_folder_id: null,
        item_type: 'file',
        item_id: 5,
        action: 'renamed',
        version: 2,
        actor_id: 1,
        ...partial,
    };
}

describe('touchesFolder', () => {
    it('matches files in, moved out of, and subfolders of the folder', () => {
        expect(touchesFolder(change({ folder_id: 10 }), 10)).toBe(true);
        expect(touchesFolder(change({ folder_id: 11, previous_folder_id: 10, action: 'moved' }), 10)).toBe(true);
        expect(
            touchesFolder(change({ item_type: 'folder', folder_id: 12, item_id: 12, parent_folder_id: 10 }), 10),
        ).toBe(true);
        expect(touchesFolder(change({ folder_id: 11 }), 10)).toBe(false);
    });
});

describe('followChanges', () => {
    it('starts at the current cursor and passes each batch on', async () => {
        const controller = new AbortController();
        const bodies: unknown[] = [];
        const responses = [
            { cursor: 40 },
            { changes: [change({ id: 41 })], next_cursor: 41, has_more: false },
            { changes: [], next_cursor: 41, has_more: false },
        ];
        const fetch = vi.fn(async (_url: string, init?: RequestInit) => {
            bodies.push(JSON.parse(init?.body as string));
            const data = responses.shift();
            if (!data) controller.abort();
            return new Response(JSON.stringify({ success: true, data: data ?? { changes: [], next_cursor: 41 } }));
        });
        const seen: number[] = [];

        await followChanges({
            signal: controller.signal,
            fetch,
            token: () => 't',
            wait: 25,
            onChanges: (changes) => seen.push(...changes.map((c) => c.id)),
        });

        expect(seen).toEqual([41]);
        expect(bodies.slice(0, 3)).toEqual([{}, { cursor: 40, wait: 25 }, { cursor: 41, wait: 25 }]);
    });

    it('retries after a failed request', async () => {
        const controller = new AbortController();
        let calls = 0;
        const fetch = vi.fn(async () => {
            calls += 1;
            if (calls === 1) throw new Error('offline');
            controller.abort();
            return new Response(JSON.stringify({ success: true, data: { cursor: 1 } }));
        });

        await followChanges({ signal: controller.signal, fetch, token: () => 't', retryMs: 1, onChanges: () => {} });

        expect(calls).toBe(2);
    });

    it('starts over from the current cursor when the old one expired', async () => {
        const controller = new AbortController();
        const paths: string[] = [];
        let expired = 0;
        const fetch = vi.fn(async (url: string) => {
            paths.push(url);
            if (paths.length === 1) return new Response(JSON.stringify({ success: true, data: { cursor: 3 } }));
            if (paths.length === 2) {
                return new Response(JSON.stringify({ success: false, message: 'expired' }), { status: 410 });
            }
            controller.abort();
            return new Response(JSON.stringify({ success: true, data: { cursor: 90 } }));
        });

        await followChanges({
            signal: controller.signal,
            fetch,
            token: () => 't',
            onChanges: () => {},
            onExpired: () => {
                expired += 1;
            },
        });

        expect(expired).toBe(1);
        expect(paths).toEqual(['/api/v1/changes/cursor', '/api/v1/changes', '/api/v1/changes/cursor']);
    });
});
