package android.graphics;
public class Canvas {
    public int pixel;
    public float top;
    public void drawBitmap(Bitmap b, float x, float y, Object paint) {
        pixel = b.pixel;
        top = y;
    }
}
