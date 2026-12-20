// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vite-plus/test';
import ViewToggle, { viewShortcut } from '@/components/drive/ViewToggle';
import { stubAntdBrowserApis } from '../antdEnv';

beforeAll(stubAntdBrowserApis);
afterEach(cleanup);

const key = (k: string, altKey = false) => ({ key: k, altKey, ctrlKey: false, metaKey: false });

describe('ViewToggle', () => {
    it('marks the active layout and switches on click', () => {
        const onChange = vi.fn();
        render(<ViewToggle view="list" onChange={onChange} />);
        expect(screen.getByRole('button', { name: 'Bố cục dạng danh sách' }).getAttribute('aria-pressed')).toBe('true');
        expect(screen.getByRole('button', { name: 'Bố cục dạng lưới' }).getAttribute('aria-pressed')).toBe('false');
        fireEvent.click(screen.getByRole('button', { name: 'Bố cục dạng lưới' }));
        expect(onChange).toHaveBeenCalledWith('grid');
    });
});

describe('viewShortcut', () => {
    it('switches on Alt+V followed by L or G, and ignores L or G alone', () => {
        expect(viewShortcut(key('l'), false)).toEqual({ pending: false });
        const armed = viewShortcut(key('v', true), false);
        expect(armed).toEqual({ pending: true });
        expect(viewShortcut(key('g'), armed.pending)).toEqual({ pending: false, view: 'grid' });
        expect(viewShortcut(key('L'), true)).toEqual({ pending: false, view: 'list' });
        expect(viewShortcut(key('x'), true)).toEqual({ pending: false });
    });
});
