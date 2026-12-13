function doError() {
	throw new Error("An error has been done.");
}

async function main() {
	await new Promise(() => {
		doError();
	});
}