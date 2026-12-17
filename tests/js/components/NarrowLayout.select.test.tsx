// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import { LONG_PRESS_MS } from '@/components/useLongPress';
import { installResizeObserver, renderShell, resetResizeObserver, setShellWidth } from './narrowTestHarness';

beforeEach(() => {
    localStorage.clear();
    installResizeObserver();
    vi.useFakeTimers();
});
afterEach(() => {
    cleanup();
    vi.useRealTimers();
    resetResizeObserver();
});

const longPress = (testId: string) => {
    const row = screen.getByTestId(testId);
    fireEvent.pointerDown(row);
    act(() => {
        vi.advanceTimersByTime(LONG_PRESS_MS);
    });
    fireEvent.pointerUp(row);
};

describe('Narrow_Layout selection mode (Requirements 19.2, 19.3, 19.6)', () => {
    it('a long press selects the row, shows checkboxes and the bottom action bar', () => {
        const { onViewFile } = renderShell(639);
        expect(screen.queryByTestId('bottom-action-bar')).toBeNull();
        longPress('row-file-1');
        expect(screen.getByTestId('row-file-1').getAttribute('aria-selected')).toBe('true');
        const bar = screen.getByTestId('bottom-action-bar');
        expect(within(bar).getByText('1 selected')).toBeTruthy();
        for (const name of ['Download', 'Rename', 'Delete', 'Share', 'Star', 'Done']) {
            expect(within(bar).getByRole('button', { name })).toBeTruthy();
        }
        // The click that follows the release must not open the file.
        fireEvent.click(screen.getByRole('button', { name: 'a.txt' }));
        expect(onViewFile).not.toHaveBeenCalled();
    });

    it('a press shorter than the long-press time does not enter selection mode', () => {
        renderShell(639);
        const row = screen.getByTestId('row-file-1');
        fireEvent.pointerDown(row);
        act(() => {
            vi.advanceTimersByTime(LONG_PRESS_MS - 1);
        });
        fireEvent.pointerUp(row);
        act(() => {
            vi.advanceTimersByTime(LONG_PRESS_MS);
        });
        expect(screen.queryByTestId('bottom-action-bar')).toBeNull();
    });

    it('Select items in the options menu enters selection mode with checkboxes', () => {
        renderShell(639);
        fireEvent.click(screen.getByRole('button', { name: 'Options' }));
        fireEvent.click(screen.getByRole('menuitem', { name: 'Select items' }));
        expect(screen.getByTestId('bottom-action-bar')).toBeTruthy();
        expect(screen.getByText('0 selected')).toBeTruthy();
        expect(screen.queryByRole('menu', { name: 'Options' })).toBeNull();
    });

    it('bottom bar actions run on the selected keys', () => {
        const { onAction } = renderShell(639);
        longPress('row-file-1');
        fireEvent.click(screen.getByLabelText('Chọn b.txt'));
        const bar = screen.getByTestId('bottom-action-bar');
        expect(within(bar).getByText('2 selected')).toBeTruthy();
        fireEvent.click(within(bar).getByRole('button', { name: 'Share' }));
        expect(onAction).toHaveBeenCalledWith('share', ['file:1', 'file:2']);
    });

    it('Done leaves selection mode and clears the selection', () => {
        renderShell(639);
        longPress('row-file-1');
        fireEvent.click(within(screen.getByTestId('bottom-action-bar')).getByRole('button', { name: 'Done' }));
        expect(screen.queryByTestId('bottom-action-bar')).toBeNull();
        expect(screen.getByTestId('row-file-1').getAttribute('aria-selected')).toBe('false');
    });

    it('bottom bar buttons have a 44 px minimum hit area', () => {
        renderShell(639);
        longPress('row-file-1');
        for (const button of within(screen.getByTestId('bottom-action-bar')).getAllByRole('button')) {
            expect(button.className).toContain('min-h-11');
            expect(button.className).toContain('min-w-11');
        }
    });

    it('row checkbox wrappers, name buttons and row menus have 44 px targets', () => {
        renderShell(639);
        const row = screen.getByTestId('row-file-1');
        expect(within(row).getByLabelText('Chọn a.txt').closest('label')?.className).toContain('h-11 w-11');
        expect(within(row).getByRole('button', { name: 'a.txt' }).className).toContain('min-h-11');
        const menu = within(row).getByRole('button', { name: 'Hành động cho a.txt' });
        expect(menu.className).toContain('min-h-11');
        expect(menu.className).toContain('min-w-11');
    });

    it('long press does nothing in the wide layout', () => {
        renderShell(640);
        longPress('row-file-1');
        expect(screen.queryByTestId('bottom-action-bar')).toBeNull();
    });

    it('widening the shell leaves selection mode', () => {
        renderShell(639);
        longPress('row-file-1');
        setShellWidth(640);
        expect(screen.queryByTestId('bottom-action-bar')).toBeNull();
    });
});
