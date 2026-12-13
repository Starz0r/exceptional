function doError() {
	throw new Error("Doing an error.");
}

function main() {
	doError();
}