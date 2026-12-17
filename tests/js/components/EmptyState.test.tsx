// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vite-plus/test';
import BrowserShell from '@/components/BrowserShell';
import EmptyState, { EMPTY_STATES, type EmptyStatePage } from '@/components/EmptyState';

afterEach(cleanup);

describe('EmptyState (Requirement 18.20)', () => {
    const pages = Object.keys(EMPTY_STATES) as EmptyStatePage[];

    it.each(pages)('shows the %s title and description', (page) => {
        render(<EmptyState page={page} />);
        expect(screen.getByText(EMPTY_STATES[page].title)).toBeTruthy();
        expect(screen.getByText(EMPTY_STATES[page].description)).toBeTruthy();
    });

    it('uses a different title for every page', () => {
        expect(new Set(pages.map((p) => EMPTY_STATES[p].title)).size).toBe(pages.length);
    });

    it('lets explicit content override the page text', () => {
        render(<EmptyState page="home" content={{ title: 'Custom', description: 'Custom text' }} />);
        expect(screen.getByText('Custom')).toBeTruthy();
        expect(screen.queryByText(EMPTY_STATES.home.title)).toBeNull();
    });

    it('is what BrowserShell renders for an empty list on the given page', () => {
        render(
            <BrowserShell
                items={[]}
                browserItems={new Map()}
                emptyPage="starred"
                listProps={{}}
                onAction={() => undefined}
            />,
        );
        expect(screen.getByText(EMPTY_STATES.starred.title)).toBeTruthy();
    });

    it('shows the spinner instead of the empty state while loading (Requirement 18.21)', () => {
        render(<BrowserShell items={[]} browserItems={new Map()} loading listProps={{}} onAction={() => undefined} />);
        expect(screen.queryByTestId('empty-state')).toBeNull();
    });
});
