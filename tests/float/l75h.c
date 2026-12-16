double gd2, gx, gy; long gl;
void h1(float a, double b, double c) { gd2 *= (b / gx) * (a / 3.0); }
void h2(float a, double b, double c) { gd2 *= (b / gx) * (a * 3.0); }
void h3(float a, double b, double c) { gd2 *= (b * gx) * (a / 3.0); }
void h4(float a, double b, double c) { gd2 *= (b / (double)gl) * (a / 3.0); }
void h5(float a, double b, double c) { gd2 *= (b / (double)gl) * (c / 3.0); }
void h6(float a, double b, double c) { gd2 *= (b / gx) * (a / gy); }
void h7(float a, double b, double c) { gd2 *= b * (a / 3.0); }
void h8(float a, double b, double c) { gd2 *= (b / gx) * a; }
void h9(float a, double b, double c) { gd2 *= (b / (double)gl) * (c / gy); }
void h10(float a, double b, double c) { gd2 *= ((double)gl / b) * (c / 3.0); }
