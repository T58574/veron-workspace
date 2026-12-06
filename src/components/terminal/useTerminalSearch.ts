import { useState, useRef, useCallback } from 'react';
import { Terminal } from '@xterm/xterm';
import { SearchAddon } from '@xterm/addon-search';
import { VeronTheme } from '../../services/theme';

interface UseTerminalSearchProps {
  termRef: React.MutableRefObject<Terminal | null>;
  activeTheme?: VeronTheme;
}

export function useTerminalSearch({ termRef, activeTheme }: UseTerminalSearchProps) {
  const searchAddonRef = useRef<SearchAddon | null>(null);
  const [isSearchOpen, setIsSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [searchCaseSensitive, setSearchCaseSensitive] = useState(false);
  const [searchRegex, setSearchRegex] = useState(false);
  const [searchMatchIndex, setSearchMatchIndex] = useState(-1);
  const [searchMatchTotal, setSearchMatchTotal] = useState(0);

  const getSearchOptions = useCallback((caseSens: boolean, regex: boolean) => ({
    caseSensitive: caseSens,
    regex: regex,
    incremental: true,
    decorations: {
      matchBackground: activeTheme?.accentMuted || 'rgba(245, 158, 11, 0.25)',
      matchBorder: activeTheme?.borderAccent || 'rgba(245, 158, 11, 0.6)',
      matchOverviewRuler: activeTheme?.accent || '#f59e0b',
      activeMatchBackground: activeTheme?.accentGlow || '#f59e0b',
      activeMatchBorder: activeTheme?.accentHover || '#fbbf24',
      activeMatchColorOverviewRuler: activeTheme?.accentHover || '#fbbf24',
    },
  }), [activeTheme]);

  const handleSearchNext = useCallback((
    query = searchQuery,
    caseSens = searchCaseSensitive,
    regex = searchRegex
  ) => {
    if (!query || !searchAddonRef.current) return;
    searchAddonRef.current.findNext(query, getSearchOptions(caseSens, regex));
  }, [searchQuery, searchCaseSensitive, searchRegex, getSearchOptions]);

  const handleSearchPrev = useCallback((
    query = searchQuery,
    caseSens = searchCaseSensitive,
    regex = searchRegex
  ) => {
    if (!query || !searchAddonRef.current) return;
    searchAddonRef.current.findPrevious(query, getSearchOptions(caseSens, regex));
  }, [searchQuery, searchCaseSensitive, searchRegex, getSearchOptions]);

  const handleCloseSearch = useCallback(() => {
    setIsSearchOpen(false);
    searchAddonRef.current?.clearDecorations();
    termRef.current?.focus();
  }, [termRef]);

  const openSearch = useCallback((initialQuery?: string) => {
    setIsSearchOpen(true);
    if (initialQuery) {
      setSearchQuery(initialQuery);
      setTimeout(() => {
        searchAddonRef.current?.findNext(initialQuery, getSearchOptions(searchCaseSensitive, searchRegex));
      }, 10);
    }
  }, [searchCaseSensitive, searchRegex, getSearchOptions]);

  return {
    searchAddonRef,
    isSearchOpen,
    searchQuery,
    setSearchQuery,
    searchCaseSensitive,
    setSearchCaseSensitive,
    searchRegex,
    setSearchRegex,
    searchMatchIndex,
    setSearchMatchIndex,
    searchMatchTotal,
    setSearchMatchTotal,
    handleSearchNext,
    handleSearchPrev,
    handleCloseSearch,
    openSearch,
  };
}
