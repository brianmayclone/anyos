package android.graphics;
public class Canvas {
    public int pixel;
    public float top;
    public void drawBitmap(Bitmap b, float x, float y, Object paint) {
        pixel = b.pixel;
        top = y;
    }
    public int save() { return 0; }
    public void restore() {}
    public void translate(float x, float y) {}
    public void scale(float x, float y) {}
}
