// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';

const visit = vi.hoisted(() => vi.fn());
vi.mock('@inertiajs/react', () => ({ router: { visit } }));

import MobileNav from '@/components/MobileNav';

afterEach(() => {
    cleanup();
    visit.mockClear();
});

describe('MobileNav (Requirement 19.5)', () => {
    it('lists Home, Starred, Recent, Shared with me and Trash', () => {
        render(<MobileNav view="main" onViewChange={() => undefined} />);
        for (const name of ['Trang chính', 'Gắn sao', 'Gần đây', 'Được chia sẻ', 'Thùng rác']) {
            expect(screen.getByRole('button', { name })).toBeTruthy();
        }
    });

    it('Starred, Recent and Shared with me visit their routes', () => {
        render(<MobileNav view="main" onViewChange={() => undefined} />);
        fireEvent.click(screen.getByRole('button', { name: 'Gắn sao' }));
        fireEvent.click(screen.getByRole('button', { name: 'Gần đây' }));
        fireEvent.click(screen.getByRole('button', { name: 'Được chia sẻ' }));
        expect(visit.mock.calls.map((c) => c[0])).toEqual(['/starred', '/recent', '/shared-with-me']);
    });

    it('Home and Trash switch the Home view', () => {
        const onViewChange = vi.fn();
        render(<MobileNav view="main" onViewChange={onViewChange} />);
        fireEvent.click(screen.getByRole('button', { name: 'Thùng rác' }));
        fireEvent.click(screen.getByRole('button', { name: 'Trang chính' }));
        expect(onViewChange.mock.calls.map((c) => c[0])).toEqual(['trash', 'main']);
        expect(visit).not.toHaveBeenCalled();
    });

    it('marks the active entry and gives every link a 44 px hit area', () => {
        render(<MobileNav view="starred" onViewChange={() => undefined} />);
        expect(screen.getByRole('button', { name: 'Gắn sao' }).className).toContain('text-blue-600');
        expect(screen.getByRole('button', { name: 'Trang chính' }).className).not.toContain('text-blue-600');
        for (const button of screen.getAllByRole('button')) {
            expect(button.className).toContain('min-h-11');
            expect(button.className).toContain('min-w-11');
        }
    });
});
