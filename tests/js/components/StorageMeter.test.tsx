// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import StorageMeter, { usagePercent } from '@/components/StorageMeter';

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
});

function stubUsage(data: unknown, ok = true) {
    vi.stubGlobal(
        'fetch',
        vi.fn(async () => ({ ok: true, json: async () => ({ success: ok, data }) })),
    );
}

describe('usagePercent', () => {
    it('rounds, clamps and handles missing quota', () => {
        expect(usagePercent(1, 3)).toBe(33);
        expect(usagePercent(-5, 10)).toBe(0);
        expect(usagePercent(500, 200)).toBe(100);
        expect(usagePercent(5, 0)).toBe(0);
    });
});

describe('StorageMeter', () => {
    it('renders a progressbar with the computed percentage', async () => {
        stubUsage({ used_bytes: 50, quota_bytes: 200 });
        render(<StorageMeter />);
        const bar = await screen.findByRole('progressbar', { name: 'Dung lượng đã dùng' });
        expect(bar.getAttribute('aria-valuenow')).toBe('25');
        expect(bar.firstElementChild?.className).toContain('bg-blue-600');
    });

    it('turns red at 90% and shows infinity without a quota', async () => {
        stubUsage({ used_bytes: 95, quota_bytes: 100 });
        const { unmount } = render(<StorageMeter />);
        const bar = await screen.findByRole('progressbar');
        expect(bar.firstElementChild?.className).toContain('bg-red-500');
        unmount();
        stubUsage({ used_bytes: 10, quota_bytes: 0 });
        render(<StorageMeter />);
        await screen.findByRole('progressbar');
        expect(screen.getByTestId('storage-meter').textContent).toContain('∞');
    });

    it('renders nothing when the request fails', async () => {
        vi.stubGlobal(
            'fetch',
            vi.fn(async () => {
                throw new Error('down');
            }),
        );
        const { container } = render(<StorageMeter />);
        await Promise.resolve();
        expect(container.innerHTML).toBe('');
    });
});
