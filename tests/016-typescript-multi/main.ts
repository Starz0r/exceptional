class FooError extends Error {
	constructor(message, field, options) {
		super(message, options);
	
		this.name = this.constructor.name;
		this.field = field;
		
		if (Error.captureStackTrace) {
			Error.captureStackTrace(this, this.constructor);
		}
	}
}

class BarError extends Error {
	constructor(message, field, options) {
		super(message, options);
	
		this.name = this.constructor.name;
		this.field = field;
		
		if (Error.captureStackTrace) {
			Error.captureStackTrace(this, this.constructor);
		}
	}
}

function foo() {
	throw new FooError("This error came from foo.");
}

function bar() {
	throw new BarError("This error came from bar.");
}

function doWork() {
	if (Math.random() >= 0.5) {
		foo();
	} else {
		bar();
	}
}

function main() {
	doWork();
}