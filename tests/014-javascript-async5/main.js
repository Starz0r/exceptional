async function doError() {
	throw new Error("Doing an error.");
}

async function maybeDoWork() {
	return doError();
}

async function main() {
	await maybeDoWork();
}