// When is the last picture complete? The phone's recorder does not say; the only sure sign is the next picture starting. While the
// screen is still nothing more comes, so after a short quiet time the last picture is taken as complete. On Wi-Fi a quiet moment can
// also fall in the MIDDLE of a picture. Taking half a picture breaks the video until the next complete one, up to 10 seconds later.
// So: wait `quiet` ms, and learn from this Wi-Fi. Every pause that turns out to fall inside a picture makes the wait longer than that pause.
// If the wait was still too short, that is noticed at once and the video is started again.
import { AnnexBReader } from './h264.js';

/** Do these bytes, after `zeros` zero bytes, begin a new piece of video (00 00 01)? */
function startsPiece(zeros, bytes) {
  let z = 0;
  while (bytes[z] === 0) z++;
  return zeros + z >= 2 && bytes[z] === 1;
}

export class PatientReader {
  quiet = 250;
  #reader = new AnnexBReader();
  #zeros = 0; // zero bytes at the very end so far (a new piece begins with 00 00 01, which may be split)
  #last = 0; // when bytes last came
  #check = null; // after an early end: the first bytes that follow

  /** The next bytes. {pictures, broken}: broken means the last picture was cut in half and the video must start again. */
  push(bytes, now = performance.now()) {
    const pause = now - this.#last;
    this.#last = now;
    if (!this.#check && pause > 60 && pause < 1000 && !startsPiece(this.#zeros, bytes)) this.quiet = Math.max(this.quiet, Math.min(500, pause * 1.5));
    if (this.#check) {
      const c = this.#check;
      for (let i = 0; i < bytes.length && c.length < 6; i++) c.push(bytes[i]);
      if (c.length >= 6) {
        this.#check = null;
        let z = 0;
        while (c[z] === 0) z++;
        if (z < 2 || c[z] !== 1) {
          this.quiet = Math.min(500, this.quiet * 1.6);
          return { pictures: [], broken: true };
        }
      }
    }
    let z = 0;
    while (z < bytes.length && bytes[bytes.length - 1 - z] === 0) z++;
    this.#zeros = z === bytes.length ? this.#zeros + z : z;
    return { pictures: this.#reader.push(bytes), broken: false };
  }

  /** Nothing came for `quiet` ms. */
  settle() {
    const zeros = Math.min(3, this.#zeros);
    const pictures = this.#reader.flush();
    if (pictures.length) this.#check = Array(zeros).fill(0);
    return pictures;
  }

  /** A new recording: what was learned about this Wi-Fi is kept. */
  restart() {
    this.#reader = new AnnexBReader();
    this.#zeros = 0;
    this.#last = 0;
    this.#check = null;
  }
}
