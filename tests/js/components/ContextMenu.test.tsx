// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import ContextMenu from '@/components/ContextMenu';
import BrowserShell from '@/components/BrowserShell';
import { browserItemsFor, makeFile, makeFolder } from './shellTestFixtures';

afterEach(cleanup);

describe('ContextMenu', () => {
    it('lists the given actions, runs one and closes', () => {
        const onAction = vi.fn();
        const onClose = vi.fn();
        render(
            <ContextMenu
                position={{ x: 5, y: 6 }}
                actions={['open', 'rename', 'delete']}
                onAction={onAction}
                onClose={onClose}
            />,
        );
        expect(screen.getAllByRole('menuitem').map((e) => e.textContent)).toEqual(['Open', 'Rename', 'Delete']);
        fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
        expect(onAction).toHaveBeenCalledWith('rename');
        expect(onClose).toHaveBeenCalled();
    });

    it('is positioned at the click point, or as a bottom sheet in Narrow_Layout', () => {
        const { rerender } = render(
            <ContextMenu position={{ x: 12, y: 34 }} actions={['open']} onAction={vi.fn()} onClose={vi.fn()} />,
        );
        const menu = screen.getByRole('menu');
        expect(menu.style.left).toBe('12px');
        expect(menu.style.top).toBe('34px');
        rerender(
            <ContextMenu position={{ x: 12, y: 34 }} actions={['open']} onAction={vi.fn()} onClose={vi.fn()} sheet />,
        );
        expect(screen.getByRole('menu').className).toContain('bottom-0');
    });

    it('reads Unstar when every selected item is starred', () => {
        render(
            <ContextMenu
                position={{ x: 0, y: 0 }}
                actions={['star']}
                allStarred
                onAction={vi.fn()}
                onClose={vi.fn()}
            />,
        );
        expect(screen.getByRole('menuitem', { name: 'Unstar' })).toBeTruthy();
    });

    it('closes on Escape and on a backdrop click', () => {
        const onClose = vi.fn();
        render(<ContextMenu position={{ x: 0, y: 0 }} actions={['open']} onAction={vi.fn()} onClose={onClose} />);
        fireEvent.keyDown(document, { key: 'Escape' });
        expect(onClose).toHaveBeenCalledTimes(1);
        fireEvent.click(screen.getByTestId('context-menu-backdrop'));
        expect(onClose).toHaveBeenCalledTimes(2);
    });

    it('renders nothing when there are no entries', () => {
        render(<ContextMenu position={{ x: 0, y: 0 }} actions={[]} onAction={vi.fn()} onClose={vi.fn()} />);
        expect(screen.queryByRole('menu')).toBeNull();
    });

    it('lists page-specific extra entries after the standard ones', () => {
        const run = vi.fn();
        render(
            <ContextMenu
                position={{ x: 0, y: 0 }}
                actions={['open']}
                extra={[{ label: 'Lối tắt', run }]}
                onAction={vi.fn()}
                onClose={vi.fn()}
            />,
        );
        const labels = screen.getAllByRole('menuitem').map((e) => e.textContent);
        expect(labels).toEqual(['Open', 'Lối tắt']);
        fireEvent.click(screen.getByRole('menuitem', { name: 'Lối tắt' }));
        expect(run).toHaveBeenCalled();
    });
});

describe('ContextMenu in BrowserShell (Requirements 18.5, 18.7, 18.8)', () => {
    const file = makeFile(1, 'a.txt');
    const other = makeFile(2, 'b.txt');
    const folder = makeFolder(10, 'Docs');
    const items = [folder, file, other];
    const renderShell = (onAction = vi.fn()) => {
        render(<BrowserShell items={items} browserItems={browserItemsFor(items)} listProps={{}} onAction={onAction} />);
        return onAction;
    };

    it('opens on right click, selecting the item under the cursor', () => {
        renderShell();
        fireEvent.contextMenu(screen.getByTestId('row-file-1'), { clientX: 20, clientY: 30 });
        expect(screen.getByRole('menu')).toBeTruthy();
        expect(screen.getByTestId('row-file-1').getAttribute('aria-selected')).toBe('true');
        expect(screen.getByRole('menuitem', { name: 'Rename' })).toBeTruthy();
    });

    it('keeps the Selection when the right-clicked item is already selected, and hides rename for several items', () => {
        renderShell();
        fireEvent.click(screen.getByLabelText('Chọn a.txt'));
        fireEvent.click(screen.getByLabelText('Chọn b.txt'));
        fireEvent.contextMenu(screen.getByTestId('row-file-2'));
        expect(screen.getByTestId('row-file-1').getAttribute('aria-selected')).toBe('true');
        expect(screen.queryByRole('menuitem', { name: 'Rename' })).toBeNull();
        expect(screen.getByRole('menuitem', { name: 'Delete' })).toBeTruthy();
    });

    it('asks for confirmation before delete and only then runs the action', () => {
        const onAction = renderShell();
        fireEvent.contextMenu(screen.getByTestId('row-file-1'));
        fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
        expect(onAction).not.toHaveBeenCalled();
        expect(screen.getByRole('alertdialog')).toBeTruthy();
        fireEvent.click(within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Delete' }));
        expect(onAction).toHaveBeenCalledWith('delete', ['file:1']);
        expect(screen.queryByRole('alertdialog')).toBeNull();
    });

    it('cancelling the confirmation runs nothing', () => {
        const onAction = renderShell();
        fireEvent.contextMenu(screen.getByTestId('row-file-1'));
        fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
        fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
        expect(onAction).not.toHaveBeenCalled();
    });

    it('offers no menu entries the item does not permit', () => {
        const readOnly = browserItemsFor(items, ['file:1']);
        render(<BrowserShell items={items} browserItems={readOnly} listProps={{}} onAction={vi.fn()} />);
        fireEvent.contextMenu(screen.getByTestId('row-file-1'));
        expect(screen.queryByRole('menuitem', { name: 'Delete' })).toBeNull();
        expect(screen.queryByRole('menuitem', { name: 'Rename' })).toBeNull();
        expect(screen.getByRole('menuitem', { name: 'Open' })).toBeTruthy();
    });
});
