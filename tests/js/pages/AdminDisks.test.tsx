// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import AdminDisks from '@/pages/AdminDisks';

vi.mock('@/components/TopMenu', () => ({ default: () => null }));
vi.mock('@/components/disks/PlacementRules', () => ({ default: () => null }));
vi.mock('@/components/disks/MigrationProgress', () => ({ default: () => null }));

interface Call {
    path: string;
    body: Record<string, unknown>;
}

let calls: Call[];
let tier: 'hot' | 'cold';

function disk(id: number, name: string, extra: Record<string, unknown> = {}) {
    return {
        id,
        name,
        driver: 'local',
        is_default: false,
        is_enabled: true,
        read_only: false,
        health: { status: 'online', message: null, checked_at: null },
        tier: 'hot',
        ...extra,
    };
}

beforeEach(() => {
    calls = [];
    tier = 'hot';
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: RequestInit) => {
            const body = JSON.parse(typeof init.body === 'string' ? init.body : '{}') as Record<string, unknown>;
            calls.push({ path, body });
            if (path === '/api/v1/admin/disks/tier') tier = body.tier as 'hot' | 'cold';
            const json =
                path === '/api/v1/admin/disks'
                    ? {
                          success: true,
                          data: { disks: [disk(1, 'Main', { is_default: true }), disk(2, 'Archive', { tier })] },
                      }
                    : { success: true, data: {} };
            return { ok: true, json: async () => json } as Response;
        }),
    );
});

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
});

describe('AdminDisks tier', () => {
    it('turns a non-default disk into the cold tier and back', async () => {
        render(<AdminDisks />);
        await screen.findByText('Archive');
        expect(screen.getAllByRole('button', { name: 'Dùng làm tầng lạnh' })).toHaveLength(1);

        fireEvent.click(screen.getByRole('button', { name: 'Dùng làm tầng lạnh' }));
        await screen.findByText('Tầng lạnh');
        expect(calls.find((c) => c.path === '/api/v1/admin/disks/tier')?.body).toEqual({ disk_id: 2, tier: 'cold' });

        fireEvent.click(screen.getByRole('button', { name: 'Chuyển sang tầng nóng' }));
        await waitFor(() => expect(screen.queryByText('Tầng lạnh')).toBeNull());
        expect(calls.filter((c) => c.path === '/api/v1/admin/disks/tier').at(-1)?.body).toEqual({
            disk_id: 2,
            tier: 'hot',
        });
    });
});
