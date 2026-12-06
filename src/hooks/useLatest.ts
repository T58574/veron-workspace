import { useEffect, useRef } from 'react';

/**
 * Keeps the latest value of `value` in a ref.
 *
 * Long-lived effects — the terminal socket above all — have to read current
 * props without listing them as dependencies: adding them would tear the
 * terminal down and rebuild it on every change. Writing the ref inside an
 * effect (instead of during render) keeps the value fresh for everything
 * that runs after paint, which is where these reads happen.
 */
export function useLatest<T>(value: T): React.RefObject<T> {
  const ref = useRef(value);
  useEffect(() => {
    ref.current = value;
  }, [value]);
  return ref;
}
