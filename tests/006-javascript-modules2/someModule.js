export function doError() {
	throw new Error("Error is done.");
}

export function maybeError() {
	doError();
}