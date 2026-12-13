function doError() {
	throw new Error("Doing an error.");
}

function main() {
	new Promise(() => {
		doError();
	}).then(
		() => {}, 
		(e) => {console.log("An error was done.", e.message);}
	);
	
	new Promise(() => {
		doError();
	}).then(
		() => {}
	);
}