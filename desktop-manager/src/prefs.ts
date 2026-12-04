import { useEffect, useState } from "react";

/** View choices kept in this window's storage (columns, filters, cover size); the app works the same without it. */
export function usePref<T>(key: string, initial: T): [T, (value: T) => void] {
	const [value, setValue] = useState<T>(() => {
		try {
			const saved = localStorage.getItem(`view.${key}`);
			return saved === null ? initial : { ...initial, ...JSON.parse(saved) };
		} catch {
			return initial;
		}
	});
	useEffect(() => {
		try {
			localStorage.setItem(`view.${key}`, JSON.stringify(value));
		} catch {
			// Storage off: the choice lasts until the app closes.
		}
	}, [key, value]);
	return [value, setValue];
}
