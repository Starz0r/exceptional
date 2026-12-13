async function doError() {
	throw new Error("Doing an error.");
}

async function main() {
	await doError();
}