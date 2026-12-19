// @vitest-environment jsdom
import { cleanup, fireEvent, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vite-plus/test';
import { installResizeObserver, layoutOf, renderShell, resetResizeObserver, setShellWidth } from './narrowTestHarness';

beforeEach(() => {
    localStorage.clear();
    installResizeObserver();
});
afterEach(() => {
    cleanup();
    resetResizeObserver();
});

describe('Narrow_Layout boundary and tap (Requirements 19.1, 19.2)', () => {
    it('is narrow at 639 px and wide at 640 px of shell width', () => {
        renderShell(639);
        expect(layoutOf()).toBe('narrow');
        setShellWidth(640);
        expect(layoutOf()).toBe('wide');
        setShellWidth(639);
        expect(layoutOf()).toBe('narrow');
    });

    it('shows the options menu button only in the narrow layout', () => {
        renderShell(639);
        expect(screen.getByRole('button', { name: 'Options' })).toBeTruthy();
        setShellWidth(640);
        expect(screen.queryByRole('button', { name: 'Options' })).toBeNull();
        expect(screen.getByRole('button', { name: 'New folder' })).toBeTruthy();
    });

    it('a tap on a folder opens it', () => {
        const { onOpenFolder } = renderShell(639);
        fireEvent.click(screen.getByRole('button', { name: 'Docs' }));
        expect(onOpenFolder).toHaveBeenCalledTimes(1);
        expect(onOpenFolder.mock.calls[0][0].id).toBe(10);
    });

    it('a tap on a file opens its preview', () => {
        const { onViewFile } = renderShell(639);
        fireEvent.click(screen.getByRole('button', { name: 'a.txt' }));
        expect(onViewFile).toHaveBeenCalledTimes(1);
        expect(onViewFile.mock.calls[0][0].id).toBe(1);
    });

    it('a tap does not select the row or show checkboxes', () => {
        renderShell(639);
        fireEvent.click(screen.getByRole('button', { name: 'a.txt' }));
        expect(screen.getByTestId('row-file-1').getAttribute('aria-selected')).toBe('false');
        expect(screen.queryByTestId('bottom-action-bar')).toBeNull();
    });
});
