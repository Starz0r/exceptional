async function doError() {
	throw new Error("Doing an error.");
}

async function main() {
	await Promise.all([doError()]);
	await Promise.race([doError()]);
	await Promise.allSettled([doError()]);
	await Promise.any([doError()]);
}