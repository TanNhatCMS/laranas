// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import UploadConflictDialog from '@/components/UploadConflictDialog';
import { installResizeObserver, renderShell, resetResizeObserver, setShellWidth } from './narrowTestHarness';

beforeEach(() => {
    localStorage.clear();
    installResizeObserver();
});
afterEach(() => {
    cleanup();
    resetResizeObserver();
});

const openOptions = () => fireEvent.click(screen.getByRole('button', { name: 'Options' }));

describe('Narrow_Layout options menu (Requirements 19.4, 19.6)', () => {
    it('groups view toggle, sort, filter and new folder while search stays visible', () => {
        renderShell(639, {
            filterMenu: <button type="button">Filter type</button>,
            children: <input aria-label="search" />,
        });
        expect(screen.queryByRole('menu', { name: 'Options' })).toBeNull();
        openOptions();
        const menu = screen.getByRole('menu', { name: 'Options' });
        expect(within(menu).getByRole('group', { name: 'View' })).toBeTruthy();
        expect(within(menu).getByRole('group', { name: 'Sort' })).toBeTruthy();
        expect(within(menu).getByRole('button', { name: 'Filter type' })).toBeTruthy();
        expect(within(menu).getByRole('menuitem', { name: 'New folder' })).toBeTruthy();
        const search = screen.getByLabelText('search');
        expect(menu.contains(search)).toBe(false);
    });

    it('view toggle and sort inside the menu work', () => {
        renderShell(639);
        openOptions();
        fireEvent.click(screen.getByRole('button', { name: 'Grid' }));
        expect(localStorage.getItem('laranas.viewMode')).toBe('grid');
        fireEvent.click(screen.getByRole('button', { name: 'Size' }));
        expect(screen.getByRole('button', { name: /Size/ }).getAttribute('aria-pressed')).toBe('true');
    });

    it('New folder runs its handler and closes the menu', () => {
        const { onNewFolder } = renderShell(639);
        openOptions();
        fireEvent.click(screen.getByRole('menuitem', { name: 'New folder' }));
        expect(onNewFolder).toHaveBeenCalledTimes(1);
        expect(screen.queryByRole('menu', { name: 'Options' })).toBeNull();
    });

    it('menu controls have 44 px targets', () => {
        renderShell(639);
        openOptions();
        const menu = screen.getByRole('menu', { name: 'Options' });
        for (const button of within(menu).getAllByRole('button')) {
            expect(button.className).toContain('min-h-11');
        }
        expect(screen.getByRole('button', { name: 'Options' }).className).toContain('min-w-11');
    });
});

describe('Narrow_Layout bottom sheets (Requirements 19.5, 19.6)', () => {
    it('the context menu is a bottom sheet with 44 px entries in the narrow layout', () => {
        renderShell(639);
        fireEvent.click(screen.getByRole('button', { name: 'Hành động cho a.txt' }));
        const sheet = screen.getByRole('menu');
        expect(sheet.className).toContain('bottom-0');
        expect(sheet.className).toContain('inset-x-0');
        for (const entry of within(sheet).getAllByRole('menuitem')) {
            expect(entry.className).toContain('min-h-11');
        }
    });

    it('the context menu is a positioned popup in the wide layout', () => {
        renderShell(640);
        fireEvent.click(screen.getByRole('button', { name: 'Hành động cho a.txt' }));
        const menu = screen.getByRole('menu');
        expect(menu.className).not.toContain('inset-x-0');
        expect(menu.style.left).not.toBe('');
    });

    it('a sheet entry runs its action and closes the sheet', () => {
        const { onAction } = renderShell(639);
        fireEvent.click(screen.getByRole('button', { name: 'Hành động cho a.txt' }));
        fireEvent.click(screen.getByRole('menuitem', { name: 'Share' }));
        expect(onAction).toHaveBeenCalledWith('share', ['file:1']);
        expect(screen.queryByRole('menu')).toBeNull();
    });

    it('switching width changes the open sheet back to a popup', () => {
        renderShell(639);
        fireEvent.click(screen.getByRole('button', { name: 'Hành động cho a.txt' }));
        setShellWidth(640);
        expect(screen.getByRole('menu').className).not.toContain('inset-x-0');
    });

    it('UploadConflictDialog is a bottom sheet with 44 px buttons when sheet is set', () => {
        const onDecide = vi.fn();
        render(<UploadConflictDialog fileName="a.txt" remaining={0} sheet onDecide={onDecide} />);
        const dialog = screen.getByTestId('upload-conflict');
        expect(dialog.getAttribute('data-layout')).toBe('sheet');
        expect(dialog.className).toContain('rounded-t-lg');
        for (const button of within(dialog).getAllByRole('button')) {
            expect(button.className).toContain('min-h-11');
            expect(button.className).toContain('min-w-11');
        }
        fireEvent.click(screen.getByRole('button', { name: 'Keep both' }));
        expect(onDecide).toHaveBeenCalledWith({ action: 'keep_both', applyToAll: false });
    });

    it('UploadConflictDialog is a centred dialog by default', () => {
        render(<UploadConflictDialog fileName="a.txt" remaining={0} onDecide={() => undefined} />);
        expect(screen.getByTestId('upload-conflict').getAttribute('data-layout')).toBe('dialog');
    });
});
