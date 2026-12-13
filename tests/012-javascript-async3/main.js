function doError() {
	throw new Error("doing an error");
}

async function main() {
	await doError();
}